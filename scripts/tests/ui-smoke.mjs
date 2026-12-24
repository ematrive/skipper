// Smoke test of the real UI in Chromium with the fake backend of the manual (scripts/manual/mock.js):
// opens some views and drags the side-by-side divider, failing on errors in the page.
//
//   pnpm test:ui        (first time: pnpm exec playwright install chromium)
//
// On a failure a screenshot is saved in the system temp folder (or in $SHOTS).
import { createRequire } from "node:module";
import { fileURLToPath, pathToFileURL } from "node:url";
import os from "node:os";
import path from "node:path";
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const req = createRequire(path.join(root, "package.json"));
const { createServer } = await import(pathToFileURL(req.resolve("vite")).href);
const { chromium } = req("playwright");
const shots = process.env.SHOTS || os.tmpdir();
const server = await createServer({ root, server: { port: 1431, strictPort: true }, logLevel: "error" });
await server.listen();
const browser = await chromium.launch();
const errors = [];
// One context: a second page of it shares localStorage, as a second window of Skipper does.
const ctx = await browser.newContext({ viewport: { width: 1440, height: 880 }, colorScheme: "dark" });
const p = await ctx.newPage();
p.on("pageerror", (e) => errors.push(e.message));
p.on("console", (m) => m.type() === "error" && errors.push("console: " + m.text()));
await p.addInitScript({ path: path.join(root, "scripts/manual/mock.js") });
const version = JSON.parse((await import("node:fs")).readFileSync(path.join(root, "package.json"), "utf8")).version;
await p.addInitScript((v) => { try { localStorage.setItem("connector:lastSeenVersion", v); } catch {} }, version);
await p.goto("http://localhost:1431/");
for (const g of ["Più server", "Confronti e copie"]) await p.getByText(g, { exact: true }).first().click().catch(() => {});
await p.getByText("Demo MySQL").first().waitFor();
let failed = 0;
// ONLY=testo|altro: only the steps whose name contains one of them (and the final check of the page errors).
const step = async (name, fn) => {
  if (process.env.ONLY && !process.env.ONLY.split("|").some((o) => name.includes(o)) && name !== "nessun errore nella pagina") return;
  try { await fn(); console.log("✓", name); } catch (e) { failed++; console.log("✗", name, "—", e.message.split("\n")[0]); await p.screenshot({ path: `${shots}/fail-${name.replace(/\W+/g, "_")}.png` }); }
};
for (const [tool, text] of [["Dashboard", "Dashboard"], ["Comandi su più server", "Comandi su più server"], ["Confronto dati", "Confronto dati"]]) {
  await step(`apre ${tool}`, async () => {
    await p.getByRole("button", { name: tool }).first().click();
    await p.waitForTimeout(800);
    await p.getByText(text).nth(1).waitFor({ timeout: 5000 });
  });
}
await step("stato del server: Panoramica e Host", async () => {
  await p.getByRole("button", { name: "Dashboard" }).first().click();
  await p.getByRole("button", { name: /^(Ri)?[Cc]ontrolla$/ }).first().click().catch(() => {});
  await p.waitForTimeout(800);
  await p.getByText("demo produzione", { exact: true }).first().click();
  await p.waitForTimeout(800);
  await p.locator('[title^="Panoramica del server"]:visible').first().click();
  await p.locator('button:has-text("dettagli in Host"):visible').first().waitFor({ timeout: 5000 });
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/panoramica.png` });
  await p.locator('button:has-text("dettagli in Host"):visible').first().click();
  await p.locator("h3:visible", { hasText: "Monitoraggio" }).first().waitFor({ timeout: 5000 });
  await p.locator("p:visible", { hasText: "Ultimi 30 giorni" }).first().waitFor({ timeout: 5000 });
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/host.png` });
});
await step("Modalità brave dal tasto destro sul server: non abilitata, apre il modulo sulla casella", async () => {
  await p.getByText("File server demo", { exact: true }).first().click({ button: "right" });
  await p.getByText("Modalità brave…").first().click();
  await p.locator("label:visible", { hasText: "Modalità brave: sudo senza password a tempo" }).first().waitFor({ timeout: 5000 });
  await p.getByRole("button", { name: "Annulla", exact: true }).first().click();
});
await step("Avvia agente dal tasto destro sul server: accesso spento, apre il modulo sulla casella", async () => {
  await p.getByText("File server demo", { exact: true }).first().click({ button: "right" });
  await p.getByRole("menuitem", { name: "Avvia agente…" }).click();
  await p.locator("label.ring-violet-500:visible", { hasText: "Accesso degli agenti, in sola lettura" }).waitFor({ timeout: 5000 });
  await p.getByRole("button", { name: "Annulla", exact: true }).first().click();
});
await step("il documento non scorre: rotella a fine corsa nella Guida", async () => {
  await p.getByRole("button", { name: "Guida" }).first().click();
  await p.waitForTimeout(500);
  await p.mouse.move(900, 500);
  for (let i = 0; i < 20; i++) await p.mouse.wheel(0, 5000);
  const r = await p.evaluate(() => {
    // Even with something sticking out of the window.
    const tall = document.body.appendChild(document.createElement("div"));
    tall.style.height = "300px";
    const cs = [document.documentElement, document.body].map((e) => `${getComputedStyle(e).overflowY} ${getComputedStyle(e).overscrollBehaviorY}`);
    return { cs, y: scrollY, top: document.getElementById("root").getBoundingClientRect().top };
  });
  await p.mouse.wheel(0, 5000);
  await p.waitForTimeout(200);
  const y = await p.evaluate(() => (document.body.lastElementChild.remove(), scrollY));
  if (r.y || y || r.top || r.cs.some((c) => c !== "hidden none")) throw new Error(JSON.stringify({ ...r, y }));
});
await step("conferma di produzione su una query distruttiva", async () => {
  await p.getByText("Demo MySQL").first().click();
  await p.waitForTimeout(800);
  await p.locator('[title="Nuova query"]:visible').first().click();
  await p.locator(".cm-content:visible").last().click();
  await p.keyboard.type("DROP TABLE prova_smoke");
  await p.locator('button[title^="Esegui (⌘/Ctrl+Invio)"]:visible').first().click();
  const title = p.getByText("PRODUZIONE — Eseguire un comando distruttivo?");
  await title.waitFor({ timeout: 5000 });
  if (!(await p.locator("button.btn-danger:visible").count())) throw new Error("pulsante non rosso");
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/prod-confirm.png` });
  await p.keyboard.press("Escape");
  await title.waitFor({ state: "hidden", timeout: 3000 });
});
await step("comandi su più server: salva come procedura", async () => {
  await p.getByRole("button", { name: "Comandi su più server" }).first().click();
  await p.waitForTimeout(500);
  await p.locator("textarea:visible").first().fill("grep {{testo}} {app}/storage/logs/laravel.log");
  await p.locator('button:has-text("Salva come procedura"):visible').first().click();
  await p.locator('input:visible').last().fill("Cerca nei log");
  await p.getByRole("button", { name: "Crea la bozza" }).click();
  await p.getByText("Cerca nei log").first().waitFor({ timeout: 5000 });
  await p.locator('.cm-content:visible', { hasText: "grep {{testo}}" }).first().waitFor({ timeout: 5000 });
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/draft.png` });
});
await step("sezione Laravel: stato, code, Artisan", async () => {
  await p.getByText("demo produzione", { exact: true }).first().click();
  await p.waitForTimeout(500);
  const tab = p.locator('[title^="App Laravel: stato e azioni"]:visible').first();
  await tab.click();
  await p.locator("h3:visible", { hasText: "Stato e azioni" }).first().waitFor({ timeout: 5000 });
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/laravel.png` });
  // Three apps: the default one, «magazzino» from the server's list, «report» from a resource.
  const pick = p.locator('select[aria-label="App Laravel"]:visible').first();
  if ((await pick.locator("option").count()) !== 3) throw new Error("menu delle app: attese 3 app");
  await pick.selectOption("/var/www/magazzino/current");
  await p.locator("h3:visible", { hasText: "Stato e azioni" }).first().waitFor({ timeout: 5000 });
  await pick.selectOption("/var/www/app");
  // Log: errors of every app together, with the app's column.
  await p.locator('[title^="Errori Laravel raggruppati"]:visible').first().click();
  const logPick = p.locator('select[aria-label="App Laravel"]:visible').first();
  await logPick.selectOption("*");
  await p.locator("th:visible", { hasText: /^app$/ }).first().waitFor({ timeout: 5000 });
  await logPick.selectOption("/var/www/app");
  await tab.click();
  await p.locator('button:has-text("Code e job falliti"):visible').first().click();
  await p.getByText(/^Code app/).first().waitFor({ timeout: 5000 });
  await p.getByText("demo produzione", { exact: true }).first().click();
  await p.waitForTimeout(300);
  await tab.click();
  await p.locator('button:has-text("Artisan…"):visible').first().click();
  // Production: opening the terminal asks first.
  const open = p.getByRole("button", { name: "Apri il terminale" });
  await open.waitFor({ timeout: 3000 }).then(() => open.click(), () => {});
  await p.getByText(/^Artisan · /).first().waitFor({ timeout: 5000 });
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/artisan.png` });
  await p.mouse.click(1420, 860); // outside the dialog
  await p.getByText(/^Artisan · /).first().waitFor({ state: "hidden", timeout: 3000 });
});
await step("note fatte: completate e storico", async () => {
  await p.getByRole("button", { name: "Note" }).first().click();
  await p.waitForTimeout(500);
  const box = p.locator('input[title="Segna come fatto"]:visible').first();
  await box.click();
  const more = p.locator('button:visible', { hasText: /completat[ae] · mostra/ }).first();
  await more.waitFor({ timeout: 5000 });
  await more.click();
  await p.locator("div:visible", { hasText: /^Completate$/ }).first().waitFor({ timeout: 3000 });
  await p.getByText(/^fatta oggi/).first().waitFor({ timeout: 3000 });
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/note-fatte.png` });
  // Back as it was, for the next steps.
  await p.locator("label:visible", { hasText: "Completate" }).locator("input").uncheck();
});
await step("Note: etichette in una riga con «+N», «Fatto» solo sui Da fare, Affiancato che scorre insieme", async () => {
  await p.getByRole("button", { name: "Note" }).first().click();
  await p.waitForTimeout(300);
  // Many tags and a long note, as if changed elsewhere (notes:changed).
  await p.evaluate(() => {
    const body = Array.from({ length: 80 }, (_, i) => (i % 10 === 0 ? `## Sezione ${i / 10}` : `Riga ${i} del testo lungo della guida.`)).join("\n\n");
    const tags = ["alfa", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa", "lambda", "mu"];
    const now = new Date().toISOString();
    window.__notes.unshift({ id: "n-lunga", kind: "note", title: "Guida lunga", body, tags, pinned: true, done: false, remindAt: null, reminded: false, meetingAt: null, attendees: [], createdAt: now, updatedAt: now });
    (window.__ev?.["notes:changed"] || []).forEach((h) => window.__cbs[h]?.({ event: "notes:changed", id: 1, payload: "n-lunga" }));
  });
  const more = p.locator("button:visible", { hasText: /^\+\d+$/ }).first();
  await more.waitFor({ timeout: 5000 });
  const rows = await more.evaluate((el) => {
    const chips = [...el.parentElement.querySelectorAll(":scope > button")];
    return new Set(chips.map((c) => Math.round(c.getBoundingClientRect().top))).size;
  });
  if (rows !== 1) throw new Error(`le etichette vanno su ${rows} righe`);
  await more.click();
  const filter = p.locator('input[placeholder="Filtra le etichette…"]');
  await filter.waitFor({ timeout: 3000 });
  await filter.fill("lamb");
  await p.keyboard.press("Enter");
  await filter.waitFor({ state: "hidden", timeout: 3000 });
  await p.locator("button.bg-sky-600:visible", { hasText: "#lambda" }).first().waitFor({ timeout: 3000 });
  await p.locator("button:visible", { hasText: "#lambda" }).first().click();
  // A plain note has no «Fatto»; a to-do has it.
  const row = (t) => p.locator('[role="button"]:visible', { hasText: t }).first();
  await row("Guida lunga").click();
  await p.waitForTimeout(300);
  if (await p.locator("button:visible", { hasText: /^\s*(Fatt[oa]|Riapri)$/ }).count()) throw new Error("«Fatto» su una nota che non è da fare");
  // Made a to-do (the kind in its header, after the list's filter), it gets «Fatto»; then back.
  await p.locator("button:visible", { hasText: /^Da fare$/ }).last().click();
  await p.locator("button:visible", { hasText: /^\s*Fatto$/ }).first().waitFor({ timeout: 3000 });
  await p.locator("button:visible", { hasText: /^Nota$/ }).last().click();
  const split = p.locator("button:visible", { hasText: /^Affiancato$/ }).first();
  if (await split.count()) {
    await split.click();
    await p.waitForTimeout(300);
    await p.locator(".cm-scroller:visible").first().evaluate((el) => (el.scrollTop = el.scrollHeight / 2));
    await p.waitForTimeout(300);
    const top = await p.locator("article:visible").first().evaluate((a) => a.parentElement.scrollTop);
    if (top < 50) throw new Error(`l'anteprima non segue l'editor (scrollTop ${top})`);
    // Wheel on the preview, with irregular pauses: it never goes back up by itself (the editor's late
    // scrolls, CodeMirror measuring wrapped lines, must not pull it back).
    await p.evaluate(() => {
      const long = "Una riga lunga che va a capo più volte nell'editor stretto e cambia l'altezza stimata delle righe. ".repeat(6);
      const n = window.__notes.find((x) => x.id === "n-lunga");
      n.body = Array.from({ length: 160 }, (_, i) => (i % 10 === 0 ? `## Sezione ${i / 10}` : i % 3 ? long : `Riga ${i}.`)).join("\n\n");
      n.updatedAt = new Date().toISOString();
      (window.__ev?.["notes:changed"] || []).forEach((h) => window.__cbs[h]?.({ event: "notes:changed", id: 1, payload: "n-lunga" }));
    });
    await p.waitForTimeout(400);
    const prev = p.locator("article:visible").first();
    const prevTop = () => prev.evaluate((a) => a.parentElement.scrollTop);
    await prev.evaluate((a) => (a.parentElement.scrollTop = 0));
    await p.waitForTimeout(200);
    const box = await prev.boundingBox();
    await p.mouse.move(box.x + box.width / 2, box.y + 200);
    let last = await prevTop();
    for (let i = 0; i < 40; i++) {
      await p.mouse.wheel(0, 40 + ((i * 37) % 80));
      await p.waitForTimeout([5, 16, 40, 80][i % 4]);
      const now = await prevTop();
      if (now < last - 1) throw new Error(`l'anteprima risale da sola (${last} → ${now}, passo ${i})`);
      last = now;
    }
    if (last < 500) throw new Error(`la rotella non scorre l'anteprima (${last})`);
    await p.waitForTimeout(400);
    if ((await prevTop()) < last - 1) throw new Error(`l'anteprima risale da sola dopo lo scorrimento (${last} → ${await prevTop()})`);
    // Back to the editor (focus, as Vai alla riga and the search do): the preview follows again.
    await p.locator(".cm-content:visible").first().focus();
    await p.locator(".cm-scroller:visible").first().evaluate((el) => (el.scrollTop = 0));
    await p.waitForTimeout(300);
    if ((await prevTop()) > 120) throw new Error(`dopo il fuoco nell'editor l'anteprima non lo segue (${await prevTop()})`);
    if (process.env.SHOTS) await p.screenshot({ path: `${shots}/note-affiancato.png` });
  } else console.log("   Affiancato non disponibile a questa larghezza: scorrimento non controllato");
});
await step("Note: ⌘B grassetto (la barra laterale resta), [[ suggerisce, [[nota]] nell'anteprima, (i) scorciatoie", async () => {
  const sidebar = await p.locator("aside:visible").count();
  const cm = p.locator(".cm-content:visible").first();
  await cm.click();
  await p.keyboard.press("Control+End");
  await p.keyboard.type("\n\nparola");
  await p.keyboard.press("Shift+Control+ArrowLeft");
  await p.keyboard.press("Control+b");
  await p.waitForTimeout(200);
  if (!(await cm.textContent()).includes("**parola**")) throw new Error("⌘B non ha messo il grassetto");
  if ((await p.locator("aside:visible").count()) !== sidebar) throw new Error("⌘B ha anche aperto o chiuso la barra laterale");
  await p.keyboard.press("End");
  await p.keyboard.type(" [[");
  await p.locator(".cm-tooltip-autocomplete").waitFor({ timeout: 3000 });
  await p.keyboard.press("Escape");
  await p.keyboard.type("Nota che non esiste]]");
  await p.locator('a[title="Crea la nota «Nota che non esiste»"]').first().waitFor({ timeout: 3000 });
  await p.locator('button[title="Scorciatoie dell\'editor"]:visible').first().click();
  await p.getByText("Più cursori", { exact: true }).waitFor({ timeout: 3000 });
  await p.getByText("Markdown", { exact: true }).waitFor({ timeout: 3000 });
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/note-scorciatoie.png` });
  await p.keyboard.press("Escape");
  await p.getByText("Più cursori", { exact: true }).waitFor({ state: "hidden", timeout: 3000 });
});
await step("Testi: salva come nota", async () => {
  await p.getByRole("button", { name: "Questo Mac" }).first().click();
  await p.waitForTimeout(500);
  await p.locator('button:visible', { hasText: /^Testi$/ }).first().click();
  await p.locator('[title="Nuovo testo (⌘N)"]:visible').first().click();
  await p.locator(".cm-content:visible").last().click();
  await p.keyboard.type("Appunto dal Testi\nseconda riga");
  await p.locator('[title^="Nuovo testo"]:visible').first().waitFor();
  await p.getByText("Appunto dal Testi").first().click({ button: "right" });
  await p.getByText("Salva come nota", { exact: true }).click();
  await p.locator("h1:visible, input:visible", { hasText: "" }).first().waitFor();
  await p.getByText("Salvato nelle Note").first().waitFor({ timeout: 5000 });
  await p.locator("span:visible", { hasText: /^Appunto dal Testi$/ }).first().waitFor({ timeout: 5000 });
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/testo-nota.png` });
});
await step("Testi: un blocco incollato prende il rientro del cursore, il primo ⌘Z lo riporta com'era", async () => {
  await p.getByRole("button", { name: "Questo Mac" }).first().click();
  await p.waitForTimeout(500);
  await p.locator('button:visible', { hasText: /^Testi$/ }).first().click();
  await p.locator('[title="Nuovo testo (⌘N)"]:visible').first().click();
  const cm = p.locator(".cm-content:visible").last();
  await cm.click();
  await p.keyboard.type("    ");
  const paste = () =>
    cm.evaluate((el) => {
      const dt = new DataTransfer();
      dt.setData("text/plain", "x {\n  y\n}");
      el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
    });
  const lines = () => cm.locator(".cm-line").allInnerTexts();
  await paste();
  await p.waitForTimeout(150);
  const got = (await lines()).join("\n");
  if (got !== "    x {\n      y\n    }") throw new Error(`incollato così: ${JSON.stringify(got)}`);
  await p.keyboard.press("Control+z");
  await p.waitForTimeout(150);
  const raw = (await lines()).join("\n");
  if (raw !== "    x {\n  y\n}") throw new Error(`dopo ⌘Z: ${JSON.stringify(raw)}`);
});
await step("Testi: CSV con le colonne colorate, la colonna sotto il cursore, la riga corta e la Tabella", async () => {
  await p.getByRole("button", { name: "Questo Mac" }).first().click();
  await p.waitForTimeout(500);
  await p.locator('button:visible', { hasText: /^Testi$/ }).first().click();
  await p.locator('[title="Nuovo testo (⌘N)"]:visible').first().click();
  const cm = p.locator(".cm-content:visible").last();
  await cm.click();
  await p.keyboard.type("codice;descrizione;prezzo\n12;vite;0,10\n13;dado");
  await p.locator('select[title^="Linguaggio"]:visible').selectOption("csv");
  await p.locator(".cm-csv-c1:visible").first().waitFor({ timeout: 3000 });
  await p.getByText("separatore ;", { exact: true }).waitFor({ timeout: 2000 });
  await p.getByText("colonna 2 · descrizione", { exact: true }).waitFor({ timeout: 2000 });
  await p.locator(".cm-lintRange-warning:visible").first().waitFor({ timeout: 3000 });
  await p.locator("[data-csv-view]").getByRole("button", { name: "Affiancato" }).click();
  const table = p.locator("[data-csv-table]:visible");
  await table.locator("th", { hasText: "descrizione" }).waitFor({ timeout: 2000 });
  if ((await table.locator("tbody tr").count()) !== 2) throw new Error("righe della tabella sbagliate");
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/testi-csv.png` });
  await p.locator("[data-csv-view]").getByRole("button", { name: "Testo" }).click();
  if (await table.count()) throw new Error("tabella rimasta");
});
await step("Testi: un testo chiuso senza salvare si riapre da «Testi chiusi di recente»", async () => {
  await p.getByRole("button", { name: "Questo Mac" }).first().click();
  await p.waitForTimeout(500);
  await p.locator('button:visible', { hasText: /^Testi$/ }).first().click();
  await p.locator('[title="Nuovo testo (⌘N)"]:visible').first().click();
  await p.locator(".cm-content:visible").last().click();
  await p.keyboard.type("Bozza da recuperare");
  await p.waitForTimeout(1200);
  await p.getByText("Bozza da recuperare").first().click({ button: "right" });
  await p.getByText("Chiudi", { exact: true }).click();
  await p.getByRole("button", { name: "Chiudi senza salvare" }).click();
  await p.waitForTimeout(400);
  await p.locator('[title="Altro"]:visible').first().click();
  await p.getByText("Testi chiusi di recente…").click();
  await p.getByText(/^Bozza da recuperare · /).click();
  await p.getByText("Riaperto Bozza da recuperare").first().waitFor({ timeout: 5000 });
  await p.locator("span:visible", { hasText: /^Bozza da recuperare$/ }).first().waitFor({ timeout: 3000 });
});
await step("Seriale: porta con profilo, terminale, messaggi in testo e hex, Break", async () => {
  await p.getByRole("button", { name: "Questo Mac" }).first().click();
  await p.waitForTimeout(400);
  await p.locator("button:visible", { hasText: /^Seriale$/ }).first().click();
  await p.locator('[data-serial-port="/dev/cu.usbmodem14101"]').click();
  await p.getByLabel("Velocità (baud)").fill("115200");
  await p.getByLabel("Salva come profilo (nome, facoltativo)").fill("ESP32 banco");
  await p.getByRole("button", { name: "Collega" }).click();
  const s = p.locator('[data-serial-session="ESP32 banco"]');
  // The board's boot message in the terminal.
  await s.locator(".xterm-rows", { hasText: "ready" }).waitFor({ timeout: 5000 });
  await p.locator('[data-serial-profile="ESP32 banco"]').waitFor();
  if (!(await p.evaluate(() => window.__serialProfiles?.[0]?.config?.baud === 115200))) throw new Error("profilo non salvato a 115200");
  // Messages: a command as text (CR added), the answer with its time.
  await s.getByRole("button", { name: "Messaggi" }).click();
  await s.locator("[data-serial-input]").fill("AT");
  await s.locator("[data-serial-input]").press("Enter");
  await s.locator('[data-serial-msg="rx"]', { hasText: "OK␍␊" }).waitFor({ timeout: 3000 });
  const sent = await p.evaluate(() => window.__serialSent.at(-1));
  if (sent.join() !== "65,84,13") throw new Error(`inviato ${sent}`);
  // Hex in, hex shown.
  await s.locator("button", { hasText: /^Hex$/ }).last().click();
  await s.locator("[data-serial-input]").fill("01 03 00 00");
  await s.locator("[data-serial-input]").press("Enter");
  await s.getByRole("button", { name: "Entrambi" }).click();
  await s.getByText("01 03 02 00 2A 38 59").waitFor({ timeout: 3000 });
  if ((await p.evaluate(() => window.__serialSent.at(-1))).join() !== "1,3,0,0") throw new Error("hex non inviato");
  // A quick command kept in the profile.
  await s.locator('[title="Nuovo comando rapido"]').click();
  await p.getByLabel("Nome").fill("Reset");
  await p.getByLabel("Da inviare").fill("AT+RST");
  await p.getByLabel("In esadecimale").uncheck();
  await p.locator("button:visible", { hasText: /^Aggiungi$/ }).last().click();
  await s.getByRole("button", { name: "Reset" }).click();
  await p.waitForFunction(() => String.fromCharCode(...window.__serialSent.at(-1)) === "AT+RST\r");
  if (!(await p.evaluate(() => window.__serialProfiles[0].quick?.[0]?.data === "AT+RST"))) throw new Error("comando rapido non nel profilo");
  await s.getByRole("button", { name: "Break" }).click();
  await p.waitForFunction(() => window.__serialSignals?.some((x) => x.brk === 500));
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/seriale.png` });
});
await step("Note: versioni, conflitto con un'altra finestra, eliminate di recente", async () => {
  await p.getByRole("button", { name: "Note" }).first().click();
  await p.waitForTimeout(300);
  await p.locator('button:visible[title^="Nuova nota del tipo"]').first().click();
  await p.locator("[data-note-title]:visible").fill("Diario versioni");
  await p.locator(".cm-content:visible").first().click();
  await p.keyboard.type("Testo originale importante");
  await p.waitForTimeout(1000);
  // Emptied by mistake.
  await p.keyboard.press("ControlOrMeta+a");
  await p.keyboard.press("Backspace");
  await p.keyboard.type("x");
  await p.waitForTimeout(1000);
  // Another window saves meanwhile (no event reaches this one): the next save here is a conflict.
  await p.evaluate(() => {
    const n = window.__notes.find((x) => x.title === "Diario versioni");
    Object.assign(n, { body: "dall'altra finestra", updatedAt: new Date(Date.now() + 60_000).toISOString() });
  });
  await p.keyboard.type("y");
  await p.getByText(/era cambiata altrove/).first().waitFor({ timeout: 5000 });
  // Versioni: the original text back.
  await p.locator('button:visible[title^="Versioni:"]').first().click();
  const panel = p.locator("[data-versions]:visible").first();
  await panel.locator("button", { hasText: "salvataggio" }).first().waitFor({ timeout: 3000 });
  const rows = panel.locator("button", { hasText: /salvataggio|altra finestra|accorciasse/ });
  const n = await rows.count();
  let restored = false;
  for (let i = 0; i < n && !restored; i++) {
    await rows.nth(i).click();
    await p.waitForTimeout(300);
    if (await panel.locator(".cm-content", { hasText: "Testo originale importante" }).count()) restored = true;
  }
  if (!restored) throw new Error("nessuna versione con il testo originale");
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/note-versioni.png` });
  await panel.getByRole("button", { name: "Ripristina" }).click();
  await p.locator(".cm-content:visible", { hasText: "Testo originale importante" }).first().waitFor({ timeout: 3000 });
  // All of them deleted for good (a password pasted by mistake).
  await panel.locator('button[title^="Elimina tutte le versioni"]').click();
  await p.getByRole("button", { name: "Elimina tutte", exact: true }).click();
  await panel.getByText(/Nessuna versione ancora/).waitFor({ timeout: 3000 });
  await p.locator('button:visible[title^="Versioni:"]').first().click();
  // Deleted: back from «Eliminate di recente».
  await p.locator('button:visible[title="Elimina la nota"]').first().click();
  await p.getByRole("button", { name: "Elimina", exact: true }).click();
  await p.waitForTimeout(400);
  await p.locator("button:visible", { hasText: "Eliminate di recente" }).first().click();
  await p.getByText(/^Diario versioni · /).click();
  await p.getByText("«Diario versioni» ripristinata").first().waitFor({ timeout: 5000 });
});
await step("File di Questo Mac: tasto destro con Apri con, Mostra nel Finder, Duplica", async () => {
  await p.getByRole("button", { name: "Questo Mac" }).first().click();
  await p.locator("button:visible", { hasText: /^File$/ }).first().click();
  await p.locator("tr:visible", { hasText: "README.md" }).first().click({ button: "right" });
  for (const v of ["Mostra nel Finder", "Anteprima rapida", "Duplica", "Comprimi «README.md»"]) await p.getByRole("menuitem", { name: v, exact: true }).waitFor({ timeout: 3000 });
  await p.getByRole("menuitem", { name: "Apri con" }).hover();
  await p.getByRole("menuitem", { name: /Visual Studio Code.*predefinita/ }).waitFor({ timeout: 3000 });
  await p.getByRole("menuitem", { name: "TextEdit" }).waitFor();
  await p.getByRole("menuitem", { name: "Altra app…" }).waitFor();
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/file-apri-con.png` });
  await p.keyboard.press("Escape");
  await p.locator("tr:visible", { hasText: "storage" }).first().click({ button: "right" });
  await p.getByRole("menuitem", { name: "Mostra nel Finder" }).waitFor({ timeout: 3000 });
  if (await p.getByRole("menuitem", { name: "Apri con" }).count()) throw new Error("Apri con su una cartella");
  await p.getByRole("menuitem", { name: "Dimensione…" }).click();
  await p.getByText("«storage»: 50.0 MB su disco in 1234 file").waitFor({ timeout: 3000 });
  // Copia, then Incolla qui in a folder: a copy (the clipboard stays for another paste).
  await p.locator("tr:visible", { hasText: "README.md" }).first().click({ button: "right" });
  await p.getByRole("menuitem", { name: "Copia nome", exact: true }).waitFor({ timeout: 3000 });
  await p.getByRole("menuitem", { name: "Copia", exact: true }).click();
  await p.getByText("«README.md» da copiare").waitFor({ timeout: 3000 });
  await p.locator("tr:visible", { hasText: "public" }).first().click({ button: "right" });
  await p.getByRole("menuitem", { name: "Incolla qui (copia «README.md»)" }).click();
  // The fake backend lists the same files everywhere: README.md is already in public.
  await p.getByText("«README.md» esiste già in public").waitFor({ timeout: 3000 });
  await p.getByRole("button", { name: "Copia", exact: true }).click();
  await p.getByText(/Copiato «README\.md» in .*\/public/).waitFor({ timeout: 3000 });
  await p.locator("tr:visible", { hasText: "README.md" }).first().click({ button: "right" });
  await p.getByRole("menuitem", { name: "Incolla qui (copia «README.md»)" }).waitFor({ timeout: 3000 });
  await p.keyboard.press("Escape");
  // The same by keyboard: ⌘C on a row, ⌘V with a folder selected.
  await p.locator("tr:visible", { hasText: "routes.php" }).first().click();
  await p.keyboard.press("Control+c");
  await p.getByText("«routes.php» da copiare").waitFor({ timeout: 3000 });
  await p.locator("tr:visible", { hasText: "storage" }).first().click();
  await p.keyboard.press("Control+v");
  await p.getByText("«routes.php» esiste già in storage").waitFor({ timeout: 3000 });
  await p.getByRole("button", { name: "Annulla", exact: true }).click();
  await p.keyboard.press("Escape");
});
await step("File: Nuovo file apre l'editor con il cursore dentro", async () => {
  await p.getByRole("button", { name: "Questo Mac" }).first().click();
  await p.locator("button:visible", { hasText: /^File$/ }).first().click();
  await p.locator('button[title="Nuovo file"]:visible').first().click();
  await p.keyboard.type("nuovo-cursore.txt");
  await p.keyboard.press("Enter");
  await p.waitForFunction(() => !!document.activeElement?.closest(".cm-content"), null, { timeout: 5000 });
  await p.keyboard.type("ciao");
  await p.locator(".cm-content:visible", { hasText: "ciao" }).first().waitFor({ timeout: 3000 });
  // ⌘A in a long file: WebKit reports back a DOM selection of the drawn lines only (simulated
  // here by selecting lines 1-10 in the DOM); after ⌘A it must not shrink the selection.
  await p.keyboard.insertText(Array.from({ length: 199 }, (_, i) => `\nriga ${i + 2}`).join(""));
  const domSelect = () =>
    p.evaluate(() => {
      const lines = document.activeElement.querySelectorAll(".cm-line");
      window.getSelection().setBaseAndExtent(lines[0].firstChild, 0, lines[9].firstChild, lines[9].firstChild.length);
    });
  await p.keyboard.press("Control+Home");
  await p.waitForTimeout(200);
  await domSelect();
  await p.getByText("10 righe,").waitFor({ timeout: 3000 }).catch(() => { throw new Error("la selezione nel DOM non arriva all'editor (simulazione)"); });
  await p.keyboard.press("Meta+a");
  await p.getByText("200 righe,").waitFor({ timeout: 3000 }).catch(() => { throw new Error("⌘A non seleziona tutto"); });
  await domSelect();
  await p.waitForTimeout(300);
  if (!(await p.getByText("200 righe,").count())) throw new Error("dopo ⌘A la selezione si è ridotta alle righe del DOM");
  await p.keyboard.press("ArrowDown");
  await p.waitForTimeout(200);
  if (await p.getByText("200 righe,").count()) throw new Error("un tasto dopo ⌘A non cambia più la selezione");
  await p.locator("tr:visible", { hasText: "README.md" }).first().click();
  if (await p.evaluate(() => !!document.activeElement?.closest(".cm-content"))) throw new Error("un clic nella lista lascia il cursore nell'editor");
});
await step("Servizi MCP: cartella, dashboard con un box, aggiungi dagli strumenti, togli", async () => {
  await p.getByRole("button", { name: "tracker" }).first().click();
  await p.getByText("Carrello lento").first().waitFor({ timeout: 5000 });
  await p.getByRole("button", { name: "Pannello", exact: true }).click();
  await p.getByRole("button", { name: "Strumenti", exact: true }).click();
  await p.getByText("Registra ore").first().waitFor({ timeout: 5000 });
  await p.locator("button", { hasText: "I miei task" }).first().click();
  await p.locator('button[title="Aggiungi alla dashboard con questi valori"]').click();
  await p.getByRole("button", { name: "Aggiungi", exact: true }).last().click();
  const before = (await p.locator("[data-box]").count());
  await p.locator("[data-box]").nth(before - 1).waitFor({ timeout: 5000 });
  await p.locator("[data-box]").last().locator('button[title="Opzioni del box"]').click();
  await p.getByText("Togli dalla dashboard…").click();
  await p.getByRole("button", { name: "Togli" }).last().click();
  await p.waitForTimeout(300);
  if ((await p.locator("[data-box]").count()) !== before - 1) throw new Error("il box non è stato tolto");
  // Tables: statuses as coloured pills, sort by a click on the header, a row's detail, hidden columns.
  const box = p.locator('[data-box="b1"]');
  await box.getByText("in_progress").waitFor({ timeout: 5000 });
  await box.locator("th", { hasText: "ore" }).click();
  await box.locator("th", { hasText: "ore" }).click();
  if ((await box.locator("tbody tr").first().textContent())?.includes("Backup notturno") !== true) throw new Error("ordinamento decrescente per ore non applicato");
  await p.screenshot({ path: `${shots}/mcp-tabella.png` });
  await box.locator("tbody tr").nth(1).click();
  await box.getByText("Dettaglio della riga").waitFor({ timeout: 5000 });
  await p.keyboard.press("Escape");
  await box.locator('button[title="Opzioni del box"]').click();
  await p.getByText("Colonne…").click();
  await p.getByLabel("link").uncheck();
  await p.getByRole("button", { name: "Applica" }).click();
  await p.waitForTimeout(300);
  if (await box.locator("th", { hasText: "link" }).count()) throw new Error("la colonna nascosta si vede ancora");
  // A row action: confirmation (the tool changes data), call, then it is in «Registro».
  await box.locator("tbody tr").first().getByRole("button", { name: "+1h" }).click();
  await p.getByRole("button", { name: "Esegui" }).last().click();
  await p.getByText("+1h: fatto").first().waitFor({ timeout: 5000 });
  await p.getByRole("button", { name: "Registro", exact: true }).click();
  await p.getByText("azione", { exact: true }).first().waitFor({ timeout: 5000 });
  // Permissions: «Mai» on a tool, from the Strumenti panel.
  await p.getByRole("button", { name: "Strumenti", exact: true }).click();
  await p.locator("select[title^='Permesso']").last().selectOption("deny");
  await p.waitForTimeout(200);
  if ((await p.locator("select[title^='Permesso']").last().inputValue()) !== "deny") throw new Error("permesso non salvato");
  // The box built by the chat: its recipe run in the worker, drawn as a list.
  await p.locator('[data-box="b2"]').getByText("priorità media").waitFor({ timeout: 5000 });
  // The other views: numbers with a target, doughnut with its total, horizontal bars, progress, the day's timeline.
  await p.locator('[data-box="b3"]').getByText("su 8:00").waitFor({ timeout: 5000 });
  await p.locator('[data-box="b4"]').getByText("totale").waitFor({ timeout: 5000 });
  await p.locator('[data-box="b6"]').getByText("Backup notturno").waitFor({ timeout: 5000 });
  await p.locator('[data-box="b7"]').getByText("sito").waitFor({ timeout: 5000 });
  await p.locator('[data-box="b4"] li').first().hover().catch(() => {});
  await p.screenshot({ path: `${shots}/mcp-viste.png`, fullPage: true });
  await p.getByRole("button", { name: "Chat", exact: true }).click();
  await p.getByText("Crea un box con i miei task in corso, come elenco").waitFor({ timeout: 5000 });
  // Narrow page: the panel takes it all, the dashboard (and its header) does not show under it.
  await p.setViewportSize({ width: 820, height: 880 });
  await p.waitForTimeout(300);
  if (await p.locator('button[title="Aggiorna tutti i box"]').isVisible()) throw new Error("pagina stretta: l'intestazione della dashboard resta sotto il pannello");
  await p.setViewportSize({ width: 1440, height: 880 });
  await p.waitForTimeout(300);
  if (!(await p.locator('button[title="Aggiorna tutti i box"]').isVisible())) throw new Error("pagina larga: la dashboard non torna accanto al pannello");
  await p.locator('button[title="Chiudi"]').last().click();
});
await step("Dashboard personali: pillole, box con MCP e API, nuova dashboard vuota", async () => {
  await p.getByRole("button", { name: "Dashboard", exact: true }).first().click();
  await p.getByRole("button", { name: "Monitoraggio" }).first().waitFor({ timeout: 5000 });
  await p.getByRole("button", { name: "Vendite" }).first().click();
  const box = p.locator('[data-box="v1b1"]');
  // The Servizi MCP step set my_tasks to «Mai»: allowed again, the box (a read) runs on its own.
  await p.evaluate(() => {
    window.__mcpServers[0].perms = {};
    window.dispatchEvent(new CustomEvent("connector:mcp-servers"));
  });
  await box.getByText("Rossi srl").waitFor({ timeout: 5000 });
  await box.getByText("task_aperti").first().waitFor({ timeout: 5000 });
  // Its alert holds: bell, red strip with the message, red dot on the pill.
  await box.getByRole("alert").filter({ hasText: "Solo 2 ordini oggi" }).waitFor({ timeout: 5000 });
  await box.locator('[aria-label="Avviso acceso"]').waitFor({ timeout: 5000 });
  await p.locator('nav[aria-label="Dashboard"] [data-alert-dot]').first().waitFor({ timeout: 5000 });
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/dashboard-personale.png` });
  // A variable of the dashboard: the box using it runs again with the value chosen.
  const per = p.locator('[data-box="v1b4"]');
  await per.getByText("oggi", { exact: true }).waitFor({ timeout: 5000 });
  await p.locator('[data-vars] [role="radio"]', { hasText: "Settimana" }).click();
  await per.getByText("settimana", { exact: true }).waitFor({ timeout: 5000 });
  if (!(await p.evaluate(() => window.__mcpCalls.some((c) => c.args.includes('"since":"settimana"'))))) throw new Error("variabili: la chiamata non ha ricevuto il valore scelto");
  await p.locator("[data-vars] button", { hasText: "Predefiniti" }).click();
  await per.getByText("oggi", { exact: true }).waitFor({ timeout: 5000 });
  // An update that fails keeps the last data, with a strip saying so; «Riprova» brings it back.
  await p.evaluate(() => (window.__apiFail = true));
  await box.locator('header button[title="Aggiorna"]').click();
  await box.locator("[data-update-failed]").filter({ hasText: "HTTP 503" }).waitFor({ timeout: 5000 });
  await box.getByText("Rossi srl").waitFor({ timeout: 5000 });
  await p.evaluate(() => (window.__apiFail = false));
  await box.locator("[data-update-failed]").getByRole("button", { name: "Riprova" }).click();
  await box.locator("[data-update-failed]").waitFor({ state: "detached", timeout: 5000 });
  // Status grid: tiles grouped, how many are down, «Solo problemi».
  const grid = p.locator('[data-box="v1b2"]');
  await grid.getByText("Checkout").waitFor({ timeout: 5000 });
  await grid.getByText("1 giù").waitFor({ timeout: 5000 });
  await grid.getByRole("button", { name: /Solo problemi/ }).click();
  await grid.getByText("Newsletter").waitFor({ timeout: 5000 });
  if (await grid.getByText("Shop", { exact: true }).isVisible()) throw new Error("griglia di stato: «Solo problemi» mostra anche i siti UP");
  // The corner dragged: the box takes columns and rows of the grid, kept in the box; double click: back.
  const corner = grid.locator("[data-resize]");
  const cb = await corner.boundingBox();
  const wide = await grid.evaluate((el) => el.getBoundingClientRect().width);
  await p.mouse.move(cb.x + 5, cb.y + 5);
  await p.mouse.down();
  await p.mouse.move(cb.x - wide / 3, cb.y + 130, { steps: 5 });
  // A slow save: the size dragged stays, the old one does not come back meanwhile.
  await p.evaluate(() => (window.__saveDelay = 800));
  await p.mouse.up();
  await p.waitForTimeout(150);
  const during = await grid.evaluate((el) => el.getBoundingClientRect().width);
  await p.evaluate(() => (window.__saveDelay = 0));
  if (during > wide * 0.8) throw new Error(`ridimensionamento: durante il salvataggio il box torna alla misura di prima (${during} su ${wide})`);
  await p.waitForFunction(() => window.__mcpSaved.find((c) => c.id === "v1b2").gw === 2);
  await p.waitForTimeout(100);
  if ((await grid.evaluate((el) => el.getBoundingClientRect().width)) > wide * 0.8) throw new Error("ridimensionamento: dopo il salvataggio il box torna alla misura di prima");
  const size = await p.evaluate(() => { const b = window.__mcpSaved.find((c) => c.id === "v1b2"); return [b.gw, b.gh]; });
  if (size[0] !== 2 || size[1] < 6) throw new Error(`ridimensionamento: atteso 2 colonne e più righe, ho ${JSON.stringify(size)}`);
  await grid.locator("[data-resize]").dblclick();
  await p.waitForFunction(() => window.__mcpSaved.find((c) => c.id === "v1b2").gw === undefined);
  // Table: filter chips on «gruppo», colour rules on «uptime».
  const up = p.locator('[data-box="v1b3"]');
  await up.getByText("Checkout").waitFor({ timeout: 5000 });
  if ((await up.locator("td span.bg-red-500").count()) !== 1) throw new Error("colori a regole: serve un pallino rosso (Checkout 97,2%)");
  // The header is a table of its own above the rows: same columns, touching the rows.
  const gap = await up.evaluate((box) => {
    const ths = [...box.querySelectorAll("th")].map((c) => c.getBoundingClientRect());
    const tds = [...box.querySelector("tbody tr").cells].map((c) => c.getBoundingClientRect());
    return { cols: Math.max(...ths.map((h, i) => Math.abs(h.left - tds[i].left) + Math.abs(h.width - tds[i].width))), top: tds[0].top - ths[0].bottom };
  });
  if (gap.cols > 1 || gap.top < 0 || gap.top > 3) throw new Error(`intestazione non allineata alle righe: ${JSON.stringify(gap)}`);
  await up.locator("[data-filterbar] button", { hasText: "Marketing" }).click();
  await up.getByText("2 di 5 righe").waitFor({ timeout: 5000 });
  if (!(await p.evaluate(() => window.__mcpSaved.find((b) => b.id === "v1b3").table.filters?.gruppo?.[0] === "Marketing"))) throw new Error("filtri: la scelta non è salvata nel box");
  await up.locator('[data-filterbar] button[title="Togli tutti i filtri"]').click();
  await up.getByText("5 righe").waitFor({ timeout: 5000 });
  // The chat's last change undone: the earlier version (mock) takes its place; a removed box put back.
  await up.locator('header button[title="Opzioni del box"]').click();
  await p.getByText("Annulla l'ultima modifica della chat").click();
  await p.locator('[data-box="v1b3"]').getByText("Uptime (prima)").waitFor({ timeout: 5000 });
  await p.locator('[data-box="v1b3"] header button[title="Opzioni del box"]').click();
  await p.getByText("Togli dalla dashboard…").click();
  await p.getByRole("button", { name: "Togli", exact: true }).click();
  await p.locator('[data-box="v1b3"]').waitFor({ state: "detached", timeout: 5000 });
  await p.getByRole("button", { name: "Vendite" }).first().click({ button: "right" });
  await p.getByText("Box tolti di recente…").click();
  await p.getByRole("button", { name: "Ripristina", exact: true }).click();
  await p.locator('[data-box="v1b3"]').getByText("Uptime (prima)").waitFor({ timeout: 5000 });
  // A box added by the chat shows at once (a `board-open` of its own dashboard), with «sta lavorando» meanwhile.
  if (!(await p.locator('textarea[placeholder^="Cosa aggiungere o cambiare in Vendite"]').first().isVisible())) await p.locator('button[aria-label="Chat"]:visible').first().click();
  const ta = p.locator('textarea[placeholder^="Cosa aggiungere o cambiare in Vendite"]').first();
  await ta.fill("aggiungi un kpi dei task");
  await ta.press("Enter");
  // The first chat asks for consent.
  await p.locator("button:visible", { hasText: /^Apri la chat$/ }).first().click({ timeout: 1500 }).catch(() => {});
  await p.locator("[data-working]").first().waitFor({ timeout: 5000 });
  await p.locator('[data-box^="n"]').getByText("Box dalla chat").first().waitFor({ timeout: 5000 });
  await p.locator("[data-working]").first().waitFor({ state: "detached", timeout: 5000 });
  // «Nuova»: asked first, then undoable from the message; «Riassumi»: a new chat from a summary.
  await ta.fill("aggiungi un altro kpi");
  await ta.press("Enter");
  await p.locator("[data-working]").first().waitFor({ state: "detached", timeout: 5000 });
  await p.locator('button[title^="Nuova chat: chiude questa"]:visible').first().click();
  await p.getByRole("button", { name: "Nuova chat", exact: true }).click();
  await p.getByText("aggiungi un kpi dei task").first().waitFor({ state: "detached", timeout: 5000 });
  await p.getByRole("button", { name: "Annulla", exact: true }).click();
  await p.getByText("aggiungi un kpi dei task").first().waitFor({ timeout: 5000 });
  await p.locator('button[title^="Riassumi e ricomincia"]:visible').first().click();
  await p.getByText("Questa chat riparte dal riassunto").first().waitFor({ timeout: 5000 });
  await p.getByText("Riassunto: nella dashboard Vendite").first().waitFor({ timeout: 5000 });
  if (await p.getByText("aggiungi un kpi dei task").count()) throw new Error("riassumi: la chat nuova mostra ancora i messaggi di prima");
  await ta.fill("e adesso un grafico");
  await ta.press("Enter");
  await p.waitForFunction(() => window.__chatSent.at(-1).text.startsWith("Contesto, riassunto della chat precedente:") && window.__chatSent.at(-1).text.includes("e adesso un grafico"));
  await p.locator("[data-working]").first().waitFor({ state: "detached", timeout: 5000 });
  await p.locator('button[aria-label="Nuova dashboard"]').click();
  await p.locator('input[placeholder="per esempio: Vendite"]').fill("Supporto");
  await p.getByRole("button", { name: "Crea", exact: true }).click();
  await p.getByText("La dashboard è vuota.").first().waitFor({ timeout: 5000 });
  // Empty: its chat is open beside it, with ideas; closed and opened again from the header.
  await p.getByText("Aggiungi i miei task aperti, per priorità, in una tabella").first().waitFor({ timeout: 5000 });
  await p.locator('button[aria-label="Chiudi la chat"]:visible').first().click();
  await p.getByRole("button", { name: "Apri la chat" }).first().waitFor({ timeout: 5000 });
  await p.locator('button[aria-label="Chat"]:visible').first().click();
  await p.locator('textarea[placeholder^="Cosa aggiungere o cambiare in Supporto"]').first().waitFor({ timeout: 5000 });
  // A box duplicated right after the original, the copy moved to Supporto; Supporto duplicated.
  await p.getByRole("button", { name: "Vendite" }).first().click();
  await p.locator('[data-box="v1b2"] header button[title="Opzioni del box"]').click();
  await p.getByText("Duplica", { exact: true }).click();
  const copy = p.locator("[data-box]", { hasText: "Monitor dei siti (copia)" });
  await copy.waitFor({ timeout: 5000 });
  if (!(await p.evaluate(() => { const ids = window.__mcpSaved.map((c) => c.title); return ids[ids.indexOf("Monitor dei siti") + 1] === "Monitor dei siti (copia)"; }))) throw new Error("duplica: la copia non sta subito dopo l'originale");
  await copy.locator('header button[title="Opzioni del box"]').click();
  await p.getByText("Sposta nella dashboard").hover();
  await p.getByText("Supporto", { exact: true }).last().click();
  await copy.waitFor({ state: "detached", timeout: 5000 });
  await p.getByRole("button", { name: "Supporto" }).first().click();
  await p.locator("[data-box]", { hasText: "Monitor dei siti (copia)" }).waitFor({ timeout: 5000 });
  await p.getByRole("button", { name: "Supporto" }).first().click({ button: "right" });
  await p.getByText("Duplica", { exact: true }).click();
  await p.getByRole("button", { name: "Supporto (copia)" }).first().waitFor({ timeout: 5000 });
  // Export (the path from the save dialog) and import (a report with what was left out).
  await p.getByRole("button", { name: "Supporto", exact: true }).first().click({ button: "right" });
  await p.getByText("Esporta…").click();
  await p.waitForFunction(() => window.__exported?.path);
  await p.locator('button[aria-label="Nuova dashboard"]').click({ button: "right" });
  await p.getByText("Importa da file…").click();
  await p.getByText("Ticket: server MCP «Jira» inesistente").waitFor({ timeout: 5000 });
  await p.getByRole("button", { name: "OK", exact: true }).click();
  await p.locator("[data-box]", { hasText: "Ordini importati" }).waitFor({ timeout: 5000 });
  // Full screen: the window full screen, only the boxes, previous/next; Esc goes back.
  await p.locator('button[aria-label="Schermo intero"]:visible').first().click();
  const pres = p.locator("[data-present]");
  await pres.locator("[data-box]", { hasText: "Ordini importati" }).waitFor({ timeout: 5000 });
  await p.waitForFunction(() => window.__fullscreen === true);
  await pres.locator('button[title="Dashboard successiva"]').click();
  await pres.locator("[data-box]", { hasText: "Monitor dei siti" }).first().waitFor({ timeout: 5000 });
  await p.keyboard.press("Escape");
  await pres.waitFor({ state: "detached", timeout: 5000 });
  await p.waitForFunction(() => window.__fullscreen === false);
  await p.getByRole("button", { name: "Monitoraggio" }).first().click();
  await p.locator('h1:visible', { hasText: /^Dashboard$/ }).first().waitFor({ timeout: 5000 });
});
await step("Impostazioni: attività in background porta alla Dashboard", async () => {
  await p.locator('[title^="Impostazioni"]:visible').last().click();
  await p.waitForTimeout(400);
  await p.locator('button:visible', { hasText: /^Attività in background$/ }).first().click();
  await p.locator('button:visible', { hasText: /^Dashboard…$/ }).first().click();
  await p.locator('h1:visible, span:visible', { hasText: /^Dashboard$/ }).first().waitFor({ timeout: 5000 });
});
await step("Impostazioni: categoria Agenti", async () => {
  await p.locator('[title^="Impostazioni"]:visible').last().click();
  await p.waitForTimeout(400);
  await p.locator('button:visible', { hasText: /^Agenti$/ }).first().click();
  await p.locator(':visible', { hasText: /^Accesso da Claude Code$/ }).first().waitFor({ timeout: 5000 });
  await p.locator(':visible', { hasText: /^Modalità brave$/ }).first().waitFor({ timeout: 5000 });
  // Accesso da Claude Code: the two permissions appear once it is on, and each keeps the other.
  const row = (label) => p.locator("div.px-4.py-2:visible", { has: p.getByText(label, { exact: true }) }).locator('input[type="checkbox"]').first();
  await row("Strumenti di Skipper in Claude Code").check();
  await row("Vede cosa hai aperto").check();
  await row("Propone modifiche").check();
  await row("Procedure").check();
  await p.waitForTimeout(200);
  for (const l of ["Vede cosa hai aperto", "Propone modifiche"]) if (!(await row(l).isChecked())) throw new Error(`«${l}» spento accendendo un altro permesso`);
  await row("Strumenti di Skipper in Claude Code").uncheck();
});
await step("Impostazioni: Memoria dell'Assistente, generale e per servizio", async () => {
  await p.locator('[title^="Impostazioni"]:visible').last().click();
  await p.waitForTimeout(400);
  await p.locator('button:visible', { hasText: /^Assistente$/ }).first().click();
  const general = p.locator("textarea:visible").first();
  await general.waitFor({ timeout: 5000 });
  if ((await general.inputValue()) !== "- Rispondi in modo breve") throw new Error("memoria generale non caricata");
  await general.fill("- Rispondi in modo breve\n- Mai progetto-x");
  await general.blur();
  await p.waitForTimeout(300);
  const saved = await p.evaluate(() => window.__aiMemory?.general);
  if (saved !== "- Rispondi in modo breve\n- Mai progetto-x") throw new Error(`memoria non salvata: ${saved}`);
  await p.locator(":visible", { hasText: /^tracker$/ }).first().waitFor({ timeout: 5000 });
});
await step("Impostazioni: analisi di Host da spiegare, una casella per analisi", async () => {
  await p.locator('[title^="Impostazioni"]:visible').last().click();
  await p.locator('button:visible', { hasText: /^Avvio e comportamento$/ }).first().click();
  const box = p.locator("label:visible", { hasText: /^Sistema$/ }).locator("input");
  await box.waitFor({ timeout: 5000 });
  if (!(await box.isChecked())) throw new Error("Sistema non spuntata di default");
  await box.uncheck();
  const saved = await p.evaluate(() => JSON.parse(localStorage.getItem("connector:settings") || "{}").hostAnalysisSkip);
  if (!saved?.system) throw new Error("scelta non salvata: " + JSON.stringify(saved));
  await box.check();
  const again = await p.evaluate(() => JSON.parse(localStorage.getItem("connector:settings") || "{}").hostAnalysisSkip);
  if (again?.system) throw new Error("spunta non rimessa");
});
await step("vista affiancata e divisore", async () => {
  await p.getByText("Demo MySQL").first().click();
  await p.waitForTimeout(800);
  await p.getByText("Report", { exact: true }).first().click({ button: "right" });
  await p.getByText("Apri affiancata").first().click();
  const div = p.locator('[title^="Trascina per regolare la divisione"]');
  await div.waitFor({ timeout: 5000 });
  const box = await div.boundingBox();
  const leftW = async () => p.locator("[data-pane-box]:not(.hidden)").first().evaluate((el) => el.getBoundingClientRect().width);
  const before = await leftW();
  await p.mouse.move(box.x + 3, box.y + 200);
  await p.mouse.down();
  for (let i = 1; i <= 10; i++) await p.mouse.move(box.x + 3 - i * 20, box.y + 200);
  const during = await leftW();
  await p.mouse.up();
  await p.waitForTimeout(300);
  const after = await leftW();
  const saved = await p.evaluate(() => localStorage.getItem("split:pct"));
  console.log(`   larghezza sinistra: prima ${before.toFixed(0)}, durante ${during.toFixed(0)}, dopo ${after.toFixed(0)}, salvato ${saved}%`);
  if (!(during < before - 150)) throw new Error("il pannello non segue il trascinamento");
  if (Math.abs(after - during) > 2) throw new Error("al rilascio la misura cambia");
  if (!saved) throw new Error("misura non salvata");
  await div.dblclick();
  await p.waitForTimeout(300);
  const half = await p.evaluate(() => localStorage.getItem("split:pct"));
  if (half !== "50") throw new Error("doppio clic: " + half);
});
await step("Home affiancata: la destra resta, Affianca nella barra", async () => {
  await p.keyboard.press("Control+Shift+H");
  await p.locator('[title^="Trascina per regolare la divisione"]').waitFor({ timeout: 5000 });
  await p.locator("[data-pane-box]:not(.hidden)").first().getByRole("button", { name: "Affianca" }).first().waitFor({ timeout: 3000 });
  await p.getByText("Demo MySQL").first().click();
  await p.waitForTimeout(500);
});
await step("Note strette: elenco sopra la nota, solo Modifica e Anteprima", async () => {
  await p.setViewportSize({ width: 900, height: 880 });
  await p.getByRole("button", { name: "Note" }).first().click();
  await p.waitForTimeout(500);
  const search = p.locator('input[placeholder^="Cerca titolo"]:visible');
  if (!(await p.locator('[data-note-title]:visible').count())) await p.locator("[data-note-row]:visible, button:visible").filter({ hasText: /\S/ }).first().click();
  const show = p.locator('button[title="Mostra l\'elenco delle note"]:visible');
  await show.waitFor({ timeout: 5000 });
  if (await search.count()) throw new Error("l'elenco è aperto in un pannello stretto");
  // No room for «Affiancato»: only Modifica and Anteprima, and the editor in view.
  if (await p.locator("button:visible", { hasText: /^Affiancato$/ }).count()) throw new Error("Affiancato c'è anche nel pannello stretto");
  await p.locator("button:visible", { hasText: /^Modifica$/ }).first().waitFor({ timeout: 3000 });
  await p.locator(".cm-content:visible").first().waitFor({ timeout: 3000 });
  await show.click();
  await search.waitFor({ timeout: 3000 });
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/note-strette.png` });
  await p.keyboard.press("Escape");
  await search.waitFor({ state: "hidden", timeout: 3000 });
  await p.setViewportSize({ width: 1440, height: 880 });
  // Wide only once the side-by-side view is closed (Note may be on its right side).
  await p.locator('button[title^="Chiudi"]:visible').filter({ has: p.locator("svg") }).first().click().catch(() => {});
  await p.getByRole("button", { name: "Note" }).first().click();
  await p.waitForTimeout(400);
  const w = await p.locator('input[placeholder^="Cerca titolo"]').first().evaluate((el) => el.closest(".flex.h-full")?.getBoundingClientRect().width ?? 0);
  if (w >= 760) {
    await search.waitFor({ timeout: 3000 });
    if (!(await p.locator(".cm-content:visible").count())) throw new Error("largo, Affiancato non mostra l'editor");
  } else console.log(`   pannello delle Note ancora stretto (${w.toFixed(0)}px): controllo largo saltato`);
});
await step("avvio come alla chiusura: torna la pagina di sinistra", async () => {
  await p.getByRole("button", { name: "Dashboard" }).first().click();
  await p.waitForTimeout(500);
  await p.reload();
  await p.getByText("Demo MySQL").first().waitFor();
  await p.locator('h1:visible, span:visible', { hasText: /^Dashboard$/ }).first().waitFor({ timeout: 5000 });
});
await step("avvio come alla chiusura: server a sinistra e scheda a destra", async () => {
  await p.getByText("Demo MySQL").first().click();
  await p.waitForTimeout(800);
  await p.getByText("Report", { exact: true }).first().click({ button: "right" });
  await p.getByText("Apri affiancata").first().click();
  await p.locator('[title^="Trascina per regolare la divisione"]').waitFor({ timeout: 5000 });
  await p.waitForTimeout(500);
  for (const restore of ["true", "false"]) {
    await p.evaluate((r) => localStorage.setItem("connector:session:restore", r), restore);
    await p.reload();
    await p.getByText("Demo MySQL").first().waitFor();
    await p.locator('[title^="Trascina per regolare la divisione"]').waitFor({ timeout: 5000 });
    await p.locator("span:visible, button:visible", { hasText: /^demo produzione$/ }).first().waitFor({ timeout: 5000 });
    await p.locator("[data-pane-box]:not(.hidden)", { hasText: "Demo MySQL" }).first().waitFor({ timeout: 5000 });
  }
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/avvio-come-chiusura.png` });
  await p.evaluate(() => localStorage.setItem("connector:session:restore", "true"));
});
await step("avvio con la disposizione scelta: Note a sinistra, Password a destra", async () => {
  await p.evaluate(() => {
    const s = JSON.parse(localStorage.getItem("connector:settings") || "{}");
    localStorage.setItem("connector:settings", JSON.stringify({ ...s, startup: "layout", startupLayout: { left: "tool\tnotes", right: ["tool:passwords", "local"], cur: 0, sections: {} } }));
  });
  await p.reload();
  await p.getByText("Demo MySQL").first().waitFor();
  await p.locator("[data-note-title]:visible").first().waitFor({ timeout: 5000 });
  await p.locator('[title^="Trascina per regolare la divisione"]').waitFor({ timeout: 5000 });
  await p.locator("h1:visible, span:visible", { hasText: /^Password$/ }).first().waitFor({ timeout: 5000 });
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/avvio-disposizione.png` });
  await p.locator('[title^="Impostazioni"]:visible').last().click();
  await p.locator('button:visible', { hasText: /^Avvio e comportamento$/ }).first().click();
  await p.getByText("A destra").first().waitFor({ timeout: 5000 });
  await p.locator("li:visible", { hasText: "Questo Mac" }).first().waitFor({ timeout: 3000 });
  await p.locator('li:visible button[title="Togli dall\'avvio"]').last().click();
  if (await p.locator("li:visible", { hasText: "Questo Mac" }).count()) throw new Error("scheda non tolta");
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/impostazioni-avvio.png` });
  await p.evaluate(() => {
    const s = JSON.parse(localStorage.getItem("connector:settings") || "{}");
    delete s.startup;
    delete s.startupLayout;
    localStorage.setItem("connector:settings", JSON.stringify(s));
  });
});
await step("linguette di destra: rinomina e tastiera nel pannello al cambio", async () => {
  await p.getByText("Demo MySQL").first().click();
  await p.waitForTimeout(500);
  await p.getByText("Report", { exact: true }).first().click({ button: "right" });
  await p.getByText("Apri affiancata").first().click();
  await p.locator('[title^="Trascina per regolare la divisione"]').waitFor({ timeout: 5000 });
  await p.waitForTimeout(800);
  const right = p.locator('[data-pane-box]:not(.hidden)').last();
  await right.locator('[title="Nuova query"]:visible').first().click();
  await right.locator(".cm-content:visible").first().click();
  await p.keyboard.type("SELECT 1");
  const tabs = p.locator('[role="tablist"][aria-label="Pagine affiancate"] [role="tab"]');
  const n = await tabs.count();
  if (n < 2) throw new Error(`servono due linguette, ce ne sono ${n}`);
  const mine = await p.locator('[role="tab"][aria-selected="true"]').getAttribute("data-right-tab");
  // Rename by double click.
  await p.locator(`[data-right-tab="${mine}"]`).dblclick();
  await p.keyboard.type("Query di prova");
  await p.keyboard.press("Enter");
  await p.locator(`[data-right-tab="${mine}"]`, { hasText: "Query di prova" }).waitFor({ timeout: 3000 });
  // ⌘1, ⌘2…: the right tab with that number (also with the keyboard in the query).
  for (let i = 0; i < Math.min(n, 3); i++) {
    const tab = tabs.nth(i);
    if ((await tab.getAttribute("aria-disabled")) === "true") continue;
    await p.keyboard.press(`Meta+${i + 1}`);
    await p.waitForTimeout(250);
    if ((await tab.getAttribute("aria-selected")) !== "true") throw new Error(`⌘${i + 1} non porta alla linguetta ${i + 1}`);
  }
  await p.locator(`[data-right-tab="${mine}"]`).click();
  await p.waitForTimeout(300);
  // Another tab, then back with a click: the keyboard is in the query again.
  await p.keyboard.press("Meta+Alt+ArrowLeft");
  await p.waitForTimeout(400);
  const away = await p.evaluate(() => document.activeElement?.closest("[data-pane-key]")?.getAttribute("data-pane-key"));
  if (!away || away === mine) throw new Error(`la tastiera resta nella linguetta lasciata (${away})`);
  await p.locator(`[data-right-tab="${mine}"]`).click();
  await p.waitForTimeout(400);
  const where = await p.evaluate(() => {
    const a = document.activeElement;
    return { pane: a?.closest("[data-pane-key]")?.getAttribute("data-pane-key"), editor: !!a?.closest(".cm-content") };
  });
  if (where.pane !== mine || !where.editor) throw new Error(`focus dopo il cambio: ${JSON.stringify(where)}`);
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/linguette.png` });
  // ⌘\: the other side becomes the active one (blue line), and back with the keyboard in the query.
  const activeKey = () => p.evaluate(() => document.querySelector('[title="Lato attivo"]')?.closest("[data-pane-key]")?.getAttribute("data-pane-key"));
  await p.keyboard.press("Meta+Backslash");
  await p.waitForTimeout(300);
  if ((await activeKey()) === mine) throw new Error("⌘\\ non passa al lato sinistro");
  await p.keyboard.press("Meta+Backslash");
  await p.waitForTimeout(300);
  if ((await activeKey()) !== mine) throw new Error("⌘\\ non torna al lato destro");
  const back = await p.evaluate(() => !!document.activeElement?.closest(".cm-content"));
  if (!back) throw new Error("tornando a destra la tastiera non è nella query");
  // An editor on the left with the keyboard, on the right a tab with nothing to type in:
  // ⌘\ to the right takes the keyboard out of the left editor.
  await p.keyboard.press("Meta+Alt+ArrowLeft");
  await p.waitForTimeout(400);
  const left = p.locator("[data-pane-box]:not(.hidden)").first();
  if (!(await left.locator(".cm-content:visible").count())) await left.locator('[title="Nuova query"]:visible').first().click();
  await left.locator(".cm-content:visible").first().click();
  const leftKey = await p.evaluate(() => document.activeElement?.closest("[data-pane-key]")?.getAttribute("data-pane-key"));
  await p.keyboard.press("Meta+Backslash");
  await p.waitForTimeout(400);
  const after = await p.evaluate(() => ({ pane: document.activeElement?.closest("[data-pane-key]")?.getAttribute("data-pane-key"), editor: !!document.activeElement?.closest(".cm-content") }));
  if (after.pane === leftKey) throw new Error(`⌘\\ a destra: la tastiera resta a sinistra (${JSON.stringify(after)})`);
});
await step("vista affiancata nascosta e riaperta senza chiudere le linguette; tasto destro di Skipper", async () => {
  const divider = p.locator('[title^="Trascina per regolare la divisione"]');
  const strip = p.locator('button[title^="Mostra la vista affiancata"]');
  const tabs = p.locator('[role="tablist"][aria-label="Pagine affiancate"] [role="tab"]');
  await divider.waitFor({ timeout: 5000 });
  const n = await tabs.count();
  await p.locator('button[title^="Nascondi la vista affiancata"]').click();
  await strip.waitFor({ timeout: 3000 });
  if (await divider.count()) throw new Error("nascosta, la divisione c'è ancora");
  if (!(await strip.textContent())?.includes(String(n))) throw new Error("la striscia non dice quante linguette");
  const saved = await p.evaluate(() => JSON.parse(localStorage.getItem("connector:right-tabs") ?? "{}"));
  if (!saved.hidden || saved.tabs?.length !== n) throw new Error("stato nascosto non salvato: " + JSON.stringify(saved));
  await strip.click();
  await divider.waitFor({ timeout: 3000 });
  if ((await tabs.count()) !== n) throw new Error("riaperta, le linguette sono cambiate");
  await p.keyboard.press("Meta+Shift+Backslash");
  await strip.waitFor({ timeout: 3000 });
  await p.keyboard.press("Meta+2");
  await divider.waitFor({ timeout: 3000 });
  if ((await tabs.nth(1).getAttribute("aria-selected")) !== "true") throw new Error("⌘2 da nascosta non apre la linguetta 2");
  // Right click: Skipper's menu in an editor, none on an empty spot (never WebKit's).
  const ed = p.locator(".cm-content:visible").first();
  await ed.click({ button: "right" });
  const menu = p.locator('[role="menu"]');
  await menu.getByText("Incolla", { exact: true }).waitFor({ timeout: 2000 });
  await p.keyboard.press("Escape");
  await menu.waitFor({ state: "detached", timeout: 2000 });
  const prevented = await p.evaluate(() => {
    const ev = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 5, clientY: 5 });
    document.querySelector("main")?.dispatchEvent(ev);
    return ev.defaultPrevented;
  });
  if (!prevented) throw new Error("in un punto vuoto resta il menu di sistema");
  if (await menu.count()) throw new Error("in un punto vuoto compare un menu");
});
await step("altra finestra (⌘⇧N): parte dalla Home, non tocca la sessione, pagine web e Testi qui con «Mostrala/Mostrali qui», impostazioni condivise", async () => {
  const keys = ["connector:session", "connector:session:left", "connector:right-tabs", "connector:sections"];
  const snap = () => p.evaluate((ks) => ks.map((k) => localStorage.getItem(k)), keys);
  const before = await snap();
  const w2 = await p.context().newPage();
  w2.on("pageerror", (e) => errors.push("finestra 2: " + e.message));
  await w2.addInitScript({ path: path.join(root, "scripts/manual/mock.js") });
  await w2.addInitScript((v) => { try { localStorage.setItem("connector:lastSeenVersion", v); } catch {} }, version);
  await w2.goto("http://localhost:1431/?win=main-2");
  await w2.getByText("Demo MySQL").first().waitFor();
  await w2.locator('input[placeholder^="Cerca un server o una risorsa"]:visible').first().waitFor({ timeout: 5000 });
  if (await w2.locator('[title^="Trascina per regolare la divisione"]').count()) throw new Error("la seconda finestra ha ripreso la vista affiancata");
  await w2.getByText("Demo MySQL").first().click();
  await w2.waitForTimeout(800);
  const after = await snap();
  if (JSON.stringify(after) !== JSON.stringify(before)) throw new Error("la seconda finestra ha cambiato la sessione salvata");
  // A web page opens in this window (the native page moves here)…
  const shows = () => w2.evaluate(() => (window.__calls || []).filter(([c, a]) => c === "web_show" && a.id === "wp-1").length);
  await w2.getByText("Tasks", { exact: true }).first().click();
  await w2.waitForTimeout(500);
  const n1 = await shows();
  if (!n1) throw new Error("la pagina web non si apre nella seconda finestra");
  // …and when another window takes it, here a note with «Mostrala qui».
  await w2.evaluate(() => (window.__ev?.["web:moved"] || []).forEach((h) => window.__cbs[h]?.({ event: "web:moved", id: 1, payload: { id: "wp-1", window: "main" } })));
  const here = w2.getByRole("button", { name: "Mostrala qui" });
  await here.waitFor({ timeout: 3000 });
  await here.click();
  await w2.waitForTimeout(500);
  if ((await shows()) <= n1) throw new Error("«Mostrala qui» non riporta la pagina in questa finestra");
  // Testi: they come to this window (another one had them: here they open after it saved).
  await w2.evaluate(() => localStorage.setItem("__mockTextsOwner", "main"));
  await w2.getByRole("button", { name: "Questo Mac" }).first().click();
  await w2.locator("button:visible", { hasText: /^Testi$/ }).first().click();
  const take = w2.getByRole("button", { name: "Mostrali qui" });
  await take.waitFor({ timeout: 5000 });
  await take.click();
  await w2.locator('[title="Nuovo testo (⌘N)"]:visible').first().waitFor({ timeout: 5000 });
  const claimed = await w2.evaluate(() => (window.__calls || []).some(([c]) => c === "texts_claim"));
  if (!claimed) throw new Error("i Testi non sono stati chiesti dalla seconda finestra");
  // A setting changed here reaches the main window.
  await w2.locator('[title^="Impostazioni"]:visible').last().click();
  await w2.locator('button:visible', { hasText: /^Avvio e comportamento$/ }).first().click();
  const tour = (pg) => pg.locator("div", { hasText: /^Mostra il tutorial delle novità dopo un aggiornamento/ }).locator("xpath=ancestor::div[contains(@class,'px-4')][1]").locator('input[type="checkbox"]').first();
  const was = await tour(w2).isChecked();
  await tour(w2).setChecked(!was);
  await p.locator('[title^="Impostazioni"]:visible').last().click();
  await p.locator('button:visible', { hasText: /^Avvio e comportamento$/ }).first().click();
  await p.waitForTimeout(300);
  if ((await tour(p).isChecked()) === was) throw new Error("l'impostazione cambiata nella seconda finestra non arriva alla principale");
  await tour(p).setChecked(was);
  // Its own session, under its id.
  const own = await w2.evaluate(() => Object.keys(localStorage).filter((k) => k.endsWith("@w-main-2")));
  if (!own.some((k) => k.startsWith("connector:session:left@"))) throw new Error("la seconda finestra non salva la sua sessione: " + JSON.stringify(own));
  await w2.close();
});
await step("finestra riaperta all'avvio: torna dov'era; una nuova con lo stesso numero parte dalla Home", async () => {
  const open = async (q) => {
    const w = await p.context().newPage();
    w.on("pageerror", (e) => errors.push("finestra: " + e.message));
    await w.addInitScript({ path: path.join(root, "scripts/manual/mock.js") });
    await w.addInitScript((v) => { try { localStorage.setItem("connector:lastSeenVersion", v); } catch {} }, version);
    await w.goto(`http://localhost:1431/?${q}`);
    await w.getByText("Demo MySQL").first().waitFor();
    return w;
  };
  const a = await open("win=main-2&wid=abc123");
  await a.getByRole("button", { name: "Dashboard" }).first().click();
  await a.locator("h1:visible, span:visible", { hasText: /^Dashboard$/ }).first().waitFor({ timeout: 5000 });
  await a.waitForTimeout(500);
  await a.close();
  const back = await open("win=main-2&wid=abc123&restored");
  await back.locator("h1:visible, span:visible", { hasText: /^Dashboard$/ }).first().waitFor({ timeout: 5000 });
  if (process.env.SHOTS) await back.screenshot({ path: `${shots}/finestra-riaperta.png` });
  await back.close();
  const fresh = await open("win=main-2&wid=nuova1");
  await fresh.locator('input[placeholder^="Cerca un server o una risorsa"]:visible').first().waitFor({ timeout: 5000 });
  await fresh.close();
});
await step("menu di macOS: Vai → Dashboard, Vista → Tema, File → Nuova nota", async () => {
  const menu = (action) => p.evaluate((a) => (window.__ev?.["menu:action"] || []).forEach((h) => window.__cbs[h]?.({ event: "menu:action", id: 1, payload: a })), action);
  await menu("dashboard");
  await p.locator("h1:visible, span:visible", { hasText: /^Dashboard$/ }).first().waitFor({ timeout: 5000 });
  await menu("theme-light");
  await p.waitForTimeout(200);
  if (await p.evaluate(() => document.documentElement.classList.contains("dark"))) throw new Error("Tema chiaro dal menu non applicato");
  await menu("theme-system");
  await p.waitForTimeout(200);
  if (!(await p.evaluate(() => document.documentElement.classList.contains("dark")))) throw new Error("Tema come il Mac non tornato scuro");
  await menu("new-note");
  await p.locator("[data-note-title]:visible").first().waitFor({ timeout: 5000 });
});
await step("guida: «Come è fatto Skipper» dopo il manuale, link tra pagine tecniche e verso il manuale, ricerca con «Tecnico»", async () => {
  await p.keyboard.press("F1");
  const nav = p.locator("aside", { has: p.getByText("Guida di Skipper", { exact: true }) }).locator("nav");
  await nav.getByText("Come è fatto Skipper", { exact: true }).waitFor({ timeout: 5000 });
  await nav.getByRole("button", { name: "Sviluppo", exact: true }).click();
  const art = p.locator("article:visible");
  await art.getByRole("link", { name: "Rilascio per macOS" }).first().click();
  await art.getByRole("heading", { name: "Rilascio per macOS", level: 1 }).waitFor({ timeout: 3000 });
  await art.getByRole("link", { name: "Installare Skipper" }).first().click();
  await art.getByRole("heading", { name: "Installare Skipper", level: 1 }).waitFor({ timeout: 3000 });
  // «sicurezza» is both a chapter of the manual and a technical page: two distinct chapters.
  await nav.getByRole("button", { name: "Sicurezza", exact: true }).click();
  await art.getByRole("heading", { name: "Sicurezza", level: 1 }).waitFor({ timeout: 3000 });
  await nav.getByRole("button", { name: "Produzione e sicurezza", exact: true }).click();
  await art.getByRole("heading", { name: "Produzione e sicurezza", level: 1 }).waitFor({ timeout: 3000 });
  await p.getByPlaceholder("Cerca nella guida…").fill("vault");
  await nav.getByText(/^Tecnico · /).first().waitFor({ timeout: 3000 });
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/guida-tecnico.png` });
  await p.getByPlaceholder("Cerca nella guida…").fill("");
  await p.keyboard.press("Escape");
});
await step("brave di un collega: la voce bianca si riduce in una bolla e si riapre con un clic", async () => {
  await p.evaluate(() => {
    const now = Date.now();
    window.dispatchEvent(new CustomEvent("connector:team-brave", { detail: [{ serverId: "srv-x", serverName: "erp-prod", by: "Giulia", since: new Date(now - 10 * 60_000).toISOString(), until: new Date(now + 42 * 60_000).toISOString(), reason: "aggiornamento PHP", scope: "all" }] }));
  });
  const pill = p.getByRole("status").filter({ hasText: "acceso da Giulia" });
  await pill.waitFor({ timeout: 3000 });
  await pill.getByTitle("Riduci (resta visibile il tempo che manca)").click();
  const bubble = p.getByRole("status").filter({ hasText: /^Giulia · \d+/ });
  await bubble.waitFor({ timeout: 3000 });
  if (process.env.SHOTS) await p.waitForTimeout(700), await p.screenshot({ path: `${shots}/brave-bolla.png`, clip: { x: 1100, y: 760, width: 340, height: 120 } });
  await bubble.click();
  await pill.waitFor({ timeout: 3000 });
  await p.evaluate(() => window.dispatchEvent(new CustomEvent("connector:team-brave", { detail: [] })));
  await pill.waitFor({ state: "detached", timeout: 3000 });
});
await step("Dashboard: ricerca, periodo e Controlla alti uguali", async () => {
  await p.getByRole("button", { name: "Dashboard" }).first().click();
  const bar = p.locator("header:visible", { has: p.getByPlaceholder("Cerca (nome, server, workspace, tag)") }).first();
  const hs = await Promise.all([bar.locator("input").first(), bar.locator("select").first(), bar.getByRole("button", { name: /^(Ri)?[Cc]ontrolla$/ })].map((l) => l.boundingBox().then((b) => Math.round(b.height))));
  if (new Set(hs).size !== 1) throw new Error(`altezze diverse: ${hs.join(", ")}`);
});
await step("Tunnel: Duplica sotto l'originale, riordino trascinando", async () => {
  // The folder «cliente C», then its server (same name).
  const srvC = p.getByText("cliente C", { exact: true });
  if ((await srvC.count()) < 2) await srvC.first().click();
  await srvC.nth(1).click();
  await p.waitForTimeout(500);
  await p.locator('button:visible', { hasText: /^Tunnel$/ }).first().click();
  const rows = p.locator("[data-tunnel-row]:visible");
  await rows.first().waitFor({ timeout: 5000 });
  const names = async () => (await rows.locator("span.font-medium").allTextContents()).map((s) => s.trim());
  await rows.nth(1).hover();
  await rows.nth(1).locator('button[title^="Duplica"]').click();
  const name = p.locator("form:visible input").first();
  if ((await name.inputValue()) !== "Node-RED reparto (copia)") throw new Error(`nome: ${await name.inputValue()}`);
  await p.waitForFunction(() => [...document.querySelectorAll("form input")].some((i) => i.placeholder === "automatica" && i.value));
  await p.locator("form:visible").getByRole("button", { name: "Salva" }).click();
  await p.locator("form:visible").waitFor({ state: "detached", timeout: 5000 }).catch(() => {});
  await p.waitForTimeout(300);
  let n = await names();
  if (n[2] !== "Node-RED reparto (copia)" || n.length !== 4) throw new Error(`dopo Duplica: ${n.join(" | ")}`);
  // The last row dragged above the first.
  await rows.last().hover();
  const grip = await rows.last().locator('[title="Trascina per riordinare"]').boundingBox();
  const top = await rows.first().boundingBox();
  await p.mouse.move(grip.x + grip.width / 2, grip.y + grip.height / 2);
  await p.mouse.down();
  await p.mouse.move(grip.x + 4, grip.y - 20, { steps: 4 });
  await p.mouse.move(top.x + 200, top.y + 5, { steps: 6 });
  await p.mouse.up();
  await p.waitForTimeout(400);
  n = await names();
  if (n[0] !== "Sensore RPM 30") throw new Error(`dopo il trascinamento: ${n.join(" | ")}`);
  if (process.env.SHOTS) await p.screenshot({ path: `${shots}/tunnel.png` });
});
await step("Accesso da Claude Code: testo nei Testi e comando su Questo Mac senza Invio", async () => {
  const fire = (action) => p.evaluate((action) => (window.__ev?.["agent-event"] || []).forEach((h) => window.__cbs[h]?.({ event: "agent-event", id: 1, payload: { type: "external", action } })), action);
  await fire({ kind: "text", text: "SELECT id FROM ordini WHERE stato = 'errore';", name: "fix-ordini.sql" });
  await p.locator(".cm-content:visible", { hasText: "FROM ordini" }).first().waitFor({ timeout: 5000 });
  await p.getByText("Claude Code ha aperto un testo nei Testi in Skipper").first().waitFor({ timeout: 3000 });
  await p.evaluate(() => (window.__typed = ""));
  await fire({ kind: "command", serverId: "local", command: "du -sh ~/Downloads" });
  await p.waitForFunction(() => (window.__typed || "").includes("du -sh ~/Downloads"), null, { timeout: 5000 });
  await p.waitForTimeout(300);
  const typed = await p.evaluate(() => window.__typed);
  if (/du -sh ~\/Downloads\r/.test(typed)) throw new Error("il comando è partito: " + JSON.stringify(typed));
});
await step("Accesso da Claude Code: risponde su terminali, Testi e cosa è aperto", async () => {
  const ask = async (kind, args = {}) => {
    const id = "q" + Math.random().toString(36).slice(2);
    await p.evaluate(({ id, kind, args }) => (window.__ev?.["agent-event"] || []).forEach((h) => window.__cbs[h]?.({ event: "agent-event", id: 1, payload: { type: "uiQuery", id, kind, args } })), { id, kind, args });
    await p.waitForFunction((id) => window.__uiAnswers?.[id] !== undefined, id, { timeout: 5000 });
    return p.evaluate((id) => window.__uiAnswers[id], id);
  };
  // The previous step left a terminal of Questo Mac with a command typed in it, and a text.
  const { terminals } = await ask("terminals_list");
  const macs = terminals.filter((t) => t.server === "Questo Mac");
  if (!macs.length) throw new Error("nessun terminale di Questo Mac: " + JSON.stringify(terminals));
  const reads = [];
  for (const t of macs) reads.push(await ask("terminal_read", { id: t.id, lines: 20 }));
  if (!reads.some((r) => r.text?.includes("du -sh ~/Downloads"))) throw new Error("righe dei terminali: " + JSON.stringify(reads));
  if (!(await ask("terminal_read", { id: "nessuno" })).error) throw new Error("un terminale inesistente deve dare errore");
  const { texts } = await ask("texts_list");
  const t = texts.find((x) => x.name.includes("FROM ordini"));
  if (!t?.unsaved) throw new Error("testi: " + JSON.stringify(texts));
  if (!(await ask("text_read", { id: t.id })).text?.includes("stato = 'errore'")) throw new Error("text_read");
  const ctx = await ask("current_context");
  if (!Array.isArray(ctx.open) || !ctx.open.length) throw new Error("current_context: " + JSON.stringify(ctx).slice(0, 300));
});
await step("Avvia agente dal tasto destro sul server: Codex in un terminale nuovo", async () => {
  // Not OpenCode: the fake backend then sends a proposal, whose dialog would cover the next steps.
  await p.locator("aside").getByText("demo produzione", { exact: true }).first().click({ button: "right" });
  await p.getByRole("menuitem", { name: "Avvia agente" }).hover();
  for (const n of ["Claude Code del Mac", "OpenCode", "Nuova indagine…"]) await p.getByRole("menuitem", { name: n }).waitFor({ timeout: 3000 });
  await p.getByRole("menuitem", { name: "Codex" }).click();
  await p.getByRole("button", { name: "Avvia l'agente" }).click({ timeout: 5000 });
  // The Terminale of a production server may ask too.
  const tab = p.getByText("agente - demo produzione", { exact: true }).first();
  for (let i = 0; i < 10 && !(await tab.isVisible()); i++) {
    await p.waitForTimeout(400);
    if (await p.locator("[data-dialog]:visible").count()) await p.keyboard.press("Enter");
  }
  await tab.waitFor({ timeout: 3000 });
});
await step("terminale di un agente: linguetta «agente - <server>»", async () => {
  await p.evaluate(async () => {
    const { navigate, agentTabTitle } = await import("/src/lib/nav.ts");
    navigate({ type: "terminal", connId: "local", command: "claude --strict-mcp-config", agentSession: "prova-agente", title: agentTabTitle("cliente-uno") });
  });
  await p.getByText("agente - cliente-uno", { exact: true }).first().waitFor({ timeout: 5000 });
});
await step("Notizie: numero nella barra, scheda nella Home che apre il lettore", async () => {
  const count = p.locator("[data-news-count]").first();
  await count.waitFor({ timeout: 5000 });
  if ((await count.innerText()).trim() !== "2") throw new Error("numero delle nuove: " + (await count.innerText()));
  await p.getByRole("button", { name: "Home", exact: true }).first().click();
  const card = p.locator("[data-home-news]");
  await card.waitFor({ timeout: 5000 });
  await card.getByText("2 nuove").waitFor({ timeout: 3000 });
  // The most relevant first is not known yet (nothing scored): the newest first.
  await card.getByRole("button", { name: /Piazza Affari chiude in rialzo/ }).click();
  await p.getByText("I principali istituti hanno guadagnato").first().waitFor({ timeout: 5000 });
  await p.locator("[data-news-count]").first().waitFor({ state: "detached", timeout: 3000 });
  // Whole page: the list goes away; Esc brings it back even with the focus out of the panel (on the body).
  // Here Notizie is in the split view, narrow: a wider window gives it room for the whole page.
  await p.setViewportSize({ width: 2800, height: 880 });
  const fullBtn = p.locator("[data-news-full]:visible");
  await fullBtn.waitFor({ timeout: 3000 });
  const bar = await p.locator("[data-news-full]:visible").boundingBox();
  const pane = await p.locator("article[data-news-text]").evaluate((a) => a.closest(".overflow-y-auto").parentElement.getBoundingClientRect().right);
  if (!bar || bar.x + bar.width > pane + 1) throw new Error("pulsanti del lettore fuori dal pannello");
  await fullBtn.click();
  await p.locator("[data-news]:visible").first().waitFor({ state: "detached", timeout: 3000 });
  // With room, every width of the column is there to choose.
  await p.locator("[data-news-reading-menu]:visible").click();
  if (await p.getByRole("menuitem", { name: "Larga", exact: true }).isDisabled()) throw new Error("«Larga» spenta a tutta pagina");
  await p.keyboard.press("Escape");
  await p.evaluate(() => document.activeElement?.blur());
  await p.keyboard.press("Escape");
  await p.locator("[data-news]:visible").first().waitFor({ timeout: 3000 });
  // ✕ at whole page: the digests, still whole page (a category chosen), Esc back.
  await p.locator("[data-news-full]:visible").click();
  await p.locator('button[title="Chiudi il lettore (torna agli specchietti)"]:visible').click();
  if (await p.locator("[data-news]:visible").count()) {
    // «Tutte»: nothing to show at whole page, the list is back.
  } else {
    await p.keyboard.press("Escape");
    await p.locator("[data-news]:visible").first().waitFor({ timeout: 3000 });
  }
  await p.getByText("Piazza Affari chiude in rialzo").first().click();
  await p.getByText("I principali istituti hanno guadagnato").first().waitFor({ timeout: 5000 });
  await p.setViewportSize({ width: 1440, height: 880 });
  await p.locator(`button[title="Chiudi il lettore (torna agli specchietti)"]:visible, button[title="Torna all'elenco"]:visible`).first().click();
});
await step("Notizie: categorie, da leggere, salvate, specchietto di Claude salvato", async () => {
  await p.getByRole("button", { name: "Notizie", exact: true }).first().click();
  await p.getByText("Piazza Affari chiude in rialzo").first().waitFor({ timeout: 5000 });
  await p.getByRole("button", { name: /^Finanza e mercati/ }).first().click();
  await p.getByRole("button", { name: "Da leggere", exact: true }).click();
  if (await p.getByText("Wall Street opens flat").count()) throw new Error("una notizia letta tra quelle da leggere");
  await p.locator("button:visible", { hasText: /^Tutte$/ }).first().click();
  // The star saves it; «Salvate» shows it.
  const row = p.locator("div.group:visible", { hasText: "Gas prices fall" }).first();
  await row.hover();
  await row.locator('button[title^="Salva (resta"]').click();
  await p.getByRole("button", { name: "Salvate", exact: true }).click();
  await p.getByText("Gas prices fall").first().waitFor({ timeout: 3000 });
  await p.locator("button:visible", { hasText: /^Tutte$/ }).first().click();
  // The click opens the reader: the article's paragraphs, Claude's abstract above them, the chat with the question to finish.
  await p.locator("div.group:visible", { hasText: "Piazza Affari chiude in rialzo" }).first().click();
  await p.getByText("I principali istituti hanno guadagnato").first().waitFor({ timeout: 5000 });
  if (!(await p.getByRole("heading", { name: "Le banche" }).count())) throw new Error("titoli dell'articolo non resi");
  // Scrolled down in the article, «Riassumi in italiano» goes back to the top where the box is.
  await p.setViewportSize({ width: 1440, height: 420 });
  const readerScroll = (to) => p.evaluate((to) => { const s = document.querySelector("article h2")?.closest(".overflow-y-auto"); if (to !== undefined) s.scrollTop = to; return s.scrollTop; }, to);
  if ((await readerScroll(10_000)) < 20) throw new Error("il lettore non scorre");
  await p.getByRole("button", { name: "Riassumi in italiano", exact: true }).click();
  await p.getByRole("button", { name: "Usa l'Assistente" }).click({ timeout: 2000 }).catch(() => {});
  await p.waitForFunction(() => document.querySelector("article h2")?.closest(".overflow-y-auto")?.scrollTop === 0, null, { timeout: 3000 });
  await p.locator("[data-news-summary]").first().waitFor({ timeout: 3000 });
  await p.getByText("L'articolo racconta la seduta di ieri").first().waitFor({ timeout: 15000 });
  await p.getByRole("button", { name: "Riassumi in italiano", exact: true }).waitFor({ timeout: 15000 });
  // Out of sight: «↑ Riassunto» brings it back.
  await readerScroll(10_000);
  await p.locator("[data-news-summary-pill]").click({ timeout: 3000 });
  await p.waitForFunction(() => document.querySelector("article h2")?.closest(".overflow-y-auto")?.scrollTop === 0, null, { timeout: 3000 });
  await p.locator("[data-news-summary-pill]").waitFor({ state: "detached", timeout: 3000 });
  await p.setViewportSize({ width: 1440, height: 880 });
  await p.locator('button[title="Copia il riassunto"]').click();
  await p.getByText("Riassunto copiato").waitFor({ timeout: 3000 });
  // Kept: another news and back, the abstract is there without asking Claude again.
  const asked = await p.evaluate(() => (window.__aiRequests || []).filter((r) => r.task === "newsArticle").length);
  // Narrow: the reader is in the place of the list.
  const toList = async () => { const back = p.locator(`button[title="Torna all'elenco"]:visible`); if (await back.count()) await back.first().click(); };
  await toList();
  await p.locator("div.group:visible", { hasText: "La banca centrale lascia i tassi" }).first().click();
  await p.getByText("I principali istituti hanno guadagnato").first().waitFor({ timeout: 5000 });
  if (await p.locator("[data-news-summary]").count()) throw new Error("riassunto rimasto su un'altra notizia");
  await toList();
  await p.locator("div.group:visible", { hasText: "Piazza Affari chiude in rialzo" }).first().click();
  await p.getByText("L'articolo racconta la seduta di ieri").first().waitFor({ timeout: 5000 });
  if ((await p.evaluate(() => (window.__aiRequests || []).filter((r) => r.task === "newsArticle").length)) !== asked) throw new Error("riassunto chiesto di nuovo");
  const art = await p.evaluate(() => (window.__aiRequests || []).filter((r) => r.task === "newsArticle").pop()?.context ?? "");
  if (!art.includes("I principali istituti")) throw new Error("contesto del riassunto: " + art.slice(0, 200));
  // «Ripulisci»: Claude drops the newsletter; the whole text is a click away.
  const junk = "ricevi ogni mattina la nostra Newsletter";
  await p.getByText(junk).first().waitFor({ timeout: 3000 });
  await p.getByRole("button", { name: "Ripulisci", exact: true }).click();
  await p.locator("[data-news-cleaned]").first().waitFor({ timeout: 5000 });
  if (!(await p.locator("[data-news-cleaned]").first().innerText()).includes("1 blocco tolto")) throw new Error("nota della pulizia");
  if (await p.getByText(junk).count()) throw new Error("newsletter ancora nel testo ripulito");
  if (await p.getByRole("button", { name: "Ripulisci", exact: true }).count()) throw new Error("«Ripulisci» resta dopo la pulizia");
  await p.getByRole("button", { name: "Mostra il testo completo" }).click();
  await p.getByText(junk).first().waitFor({ timeout: 3000 });
  await p.getByRole("button", { name: "Mostra il testo ripulito" }).click();
  // Reading: A+ twice (zoom of the text, remembered), serif from the menu, reading time, whole page and Esc.
  const textZoom = () => p.evaluate(() => document.querySelector("article[data-news-text]")?.style.zoom);
  if (!(await p.locator("article[data-news-text]").innerText()).match(/\d+ min di lettura/)) throw new Error("tempo di lettura mancante");
  await p.locator("[data-news-reading-bigger]:visible").click();
  await p.locator("[data-news-reading-bigger]:visible").click();
  if ((await textZoom()) !== "1.2") throw new Error("zoom del testo: " + (await textZoom()));
  if (!(await p.evaluate(() => localStorage.getItem("news:reading") ?? "")).includes('"size":4')) throw new Error("dimensione non ricordata");
  await p.locator("[data-news-reading-menu]:visible").click();
  await p.getByText("Con grazie (da giornale)").click();
  if (!(await p.locator("article[data-news-text]").getAttribute("class")).includes("font-serif")) throw new Error("carattere con grazie non applicato");
  // Narrow panel: the other widths would look the same, greyed with a note.
  await p.locator("[data-news-reading-menu]:visible").click();
  if (!(await p.getByRole("menuitem", { name: "Larga", exact: true }).isDisabled())) throw new Error("«Larga» attiva in un pannello stretto");
  await p.getByText("Si vede a tutta pagina").waitFor({ timeout: 2000 });
  await p.keyboard.press("Escape");
  await p.locator("[data-news-reading-menu]:visible").click();
  await p.getByText("Dimensione normale").click();
  await p.locator("[data-news-reading-menu]:visible").click();
  await p.getByText("Normale", { exact: true }).click();
  if ((await textZoom()) !== "1") throw new Error("dimensione normale: " + (await textZoom()));
  await p.locator('button[title="Togli il riassunto"]').click();
  await p.locator("[data-news-summary]").waitFor({ state: "detached", timeout: 3000 });
  await p.locator(`button[title="Chiedi all'Assistente su questa notizia"]:visible`).click();
  const box = p.getByPlaceholder(/^Chiedi all'Assistente/);
  await box.waitFor({ timeout: 3000 });
  const draft = await box.inputValue();
  if (!draft.startsWith("A proposito della notizia «Piazza Affari")) throw new Error("bozza della chat: " + draft);
  if ((await p.evaluate(() => (window.__chatSent || []).length)) > 0) throw new Error("la domanda è partita da sola");
  await box.fill("");
  await p.keyboard.press("Escape");
  await p.locator(`button[title="Chiudi il lettore (torna agli specchietti)"]:visible, button[title="Torna all'elenco"]:visible`).first().click();
  // Narrow (side by side): the list stays whole and the digests open in its place.
  const list = await p.getByText("Piazza Affari chiude in rialzo").first().boundingBox();
  if (!list || list.width < 300) throw new Error("elenco schiacciato: " + JSON.stringify(list));
  if (!(await p.getByRole("button", { name: "Riassumi", exact: true }).isVisible())) await p.locator('button[title="Mostra gli specchietti di Claude"]:visible').first().click();
  await p.getByRole("button", { name: "Riassumi", exact: true }).click();
  await p.getByRole("button", { name: "Usa l'Assistente" }).click({ timeout: 2000 }).catch(() => {});
  await p.getByText("Wall Street apre poco mossa").first().waitFor({ timeout: 15000 });
  const sent = await p.evaluate(() => (window.__aiRequests || []).filter((r) => r.task === "newsDigest").pop()?.context ?? "");
  if (!sent.includes("Cosa interessa all'utente: Titoli del FTSE MIB") || !sent.includes("Piazza Affari chiude in rialzo")) throw new Error("contesto dello specchietto: " + sent.slice(0, 300));
  if (!(await p.evaluate(() => (window.__news?.digests ?? []).length))) throw new Error("specchietto non salvato");
});
await step("Notizie: per rilevanza, feed trovato da un sito, impostazioni del mattino", async () => {
  await p.getByRole("button", { name: /^Finanza e mercati/ }).first().click();
  // Narrow (side by side): the digest covers the list; the panel button brings it back.
  if (!(await p.locator("select:visible").filter({ hasText: "Per rilevanza" }).count())) await p.locator('button[title^="Nascondi il pannello"]:visible').first().click();
  await p.locator("select:visible").filter({ hasText: "Per rilevanza" }).first().selectOption("relevance");
  await p.getByRole("button", { name: "Usa l'Assistente" }).click({ timeout: 2000 }).catch(() => {});
  await p.waitForFunction(() => (window.__newsRanked ?? 0) > 0, null, { timeout: 5000 });
  const first = p.locator("[data-news]:visible").first();
  await first.getByText("Piazza Affari chiude in rialzo").waitFor({ timeout: 3000 });
  if (!(await first.locator('[aria-label="Da non perdere"]').count())) throw new Error("manca il segno delle notizie da non perdere");
  // The whole list by score once Claude is done (not reloaded again «Più recenti»).
  await p.waitForTimeout(300);
  if ((await p.evaluate(() => window.__newsLastSort)) !== "relevance") throw new Error("elenco ricaricato per data dopo la valutazione");
  // Day by day (a header for each), the score within the day.
  const order = await p.evaluate(() => [...document.querySelectorAll("[data-news]")].filter((e) => e.offsetParent).map((e) => { const i = window.__news.items.find((x) => e.textContent.includes(x.title)); return { r: i?.relevance ?? -1, day: new Date(i.published).toDateString() }; }));
  if (order.length < 3 || order.some((o, k) => k && o.day === order[k - 1].day && o.r > order[k - 1].r)) throw new Error("non in ordine di rilevanza: " + JSON.stringify(order));
  if ((await p.locator("[data-news-day]:visible").count()) !== new Set(order.map((o) => o.day)).size) throw new Error("intestazioni dei giorni");
  await p.locator("[data-news-day]:visible", { hasText: "Oggi" }).first().waitFor({ timeout: 2000 });
  // Out of the interests (0): in «Tutte», not in «Da leggere».
  const crypto = "Bitcoin, la criptovaluta";
  await p.locator("[data-news]:visible", { hasText: crypto }).first().waitFor({ timeout: 2000 });
  if (!(await p.locator("[data-news]:visible", { hasText: crypto }).first().innerText()).includes("fuori dai tuoi interessi")) throw new Error("manca la nota «fuori dai tuoi interessi»");
  if (await p.locator("[data-news] .opacity-50").count()) throw new Error("notizie attenuate per il punteggio");
  await p.getByRole("button", { name: "Da leggere", exact: true }).click();
  await p.locator("[data-news]:visible").first().waitFor({ timeout: 3000 });
  if (await p.locator("[data-news]:visible", { hasText: crypto }).count()) throw new Error("notizia fuori dagli interessi in «Da leggere»");
  await p.locator("button:visible", { hasText: /^Tutte$/ }).first().click();
  // A news just arrived: scored by itself, without asking.
  const before = await p.evaluate(() => window.__newsRanked);
  await p.evaluate(() => {
    window.__news.items.unshift({ ...window.__news.items[0], key: "example.com/n99", url: "https://example.com/n99", title: "Le banche europee aprono in rialzo", published: new Date().toISOString(), relevance: null, read: false, fresh: false });
  });
  await p.getByRole("button", { name: "Da leggere", exact: true }).click();
  await p.locator("button:visible", { hasText: /^Tutte$/ }).first().click();
  await p.waitForFunction((b) => window.__newsRanked > b, before, { timeout: 5000 });
  await p.locator("[data-news]:visible", { hasText: "Le banche europee aprono in rialzo" }).locator('[aria-label="Da non perdere"]').waitFor({ timeout: 3000 });
  // Another category with «Cosa ti interessa»: its news scored by themselves on opening.
  await p.evaluate(() => { window.__news.cats.find((c) => c.id === "c-ai").interests = "Modelli open source e regole europee"; });
  const beforeAi = await p.evaluate(() => window.__newsRanked);
  await p.getByRole("button", { name: /^Intelligenza artificiale/ }).first().click();
  await p.waitForFunction((b) => window.__newsRanked > b, beforeAi, { timeout: 5000 });
  if (!(await p.evaluate(() => window.__news.items.filter((i) => i.categoryId === "c-ai").every((i) => i.relevance != null)))) throw new Error("categoria aperta non valutata");
  // Without «Cosa ti interessa»: said, and the list by date.
  await p.getByRole("button", { name: /^Sviluppo software/ }).first().click();
  await p.locator("[data-news-no-interests]").getByText("«Sviluppo software» non ha «Cosa ti interessa»").waitFor({ timeout: 3000 });
  await p.getByRole("button", { name: /^Finanza e mercati/ }).first().click();
  if (await p.locator("[data-news-no-interests]").count()) throw new Error("avviso degli interessi su una categoria che li ha");
  // Filters: today, one outlet, «In evidenza»; none left: «Togli i filtri».
  const rows = () => p.locator("[data-news]:visible");
  // The outlets: a search in the popover, Invio chooses the first one found.
  const chooseSource = async (name) => {
    await p.locator("[data-news-source]:visible > button").click();
    if (name) await p.getByPlaceholder("Cerca una testata").fill(name);
    if (name) await p.getByPlaceholder("Cerca una testata").press("Enter");
    else await p.locator("[data-news-source] [role=option]", { hasText: "Tutte le testate" }).click();
  };
  await p.locator("select[data-news-period]:visible").selectOption("today");
  await rows().filter({ hasText: "Piazza Affari" }).first().waitFor({ timeout: 3000 });
  await rows().filter({ hasText: "Bitcoin" }).first().waitFor({ state: "detached", timeout: 3000 });
  await p.locator("select[data-news-period]:visible").selectOption("");
  await rows().filter({ hasText: "Bitcoin" }).first().waitFor({ timeout: 3000 });
  await p.locator("[data-news-source]:visible > button").click();
  await p.getByPlaceholder("Cerca una testata").fill("world");
  if ((await p.locator("[data-news-source] [role=option]").count()) !== 1) throw new Error("ricerca delle testate");
  await p.getByPlaceholder("Cerca una testata").press("Enter");
  await rows().filter({ hasText: "Piazza Affari" }).first().waitFor({ state: "detached", timeout: 3000 });
  if ((await rows().allInnerTexts()).some((t) => !t.includes("World Markets"))) throw new Error("altre testate con il filtro per testata");
  await chooseSource("");
  await p.getByRole("button", { name: "In evidenza" }).click();
  await rows().filter({ hasText: "Bitcoin" }).first().waitFor({ state: "detached", timeout: 3000 });
  const hotRows = await rows().count();
  if (!hotRows || (await rows().locator('[aria-label="Da non perdere"], [aria-label="Interessante"]').count()) !== hotRows) throw new Error("«In evidenza» mostra notizie senza fiamma");
  await chooseSource("Crypto Daily");
  await p.getByText("Nessuna notizia con questi filtri.").waitFor({ timeout: 3000 });
  await p.getByRole("button", { name: "Togli i filtri" }).click();
  await rows().filter({ hasText: "Bitcoin" }).first().waitFor({ timeout: 3000 });
  if ((await p.evaluate(() => window.__newsLastSort)) !== "relevance") throw new Error("ordine perso togliendo i filtri");
  await p.locator("select:visible").filter({ hasText: "Per rilevanza" }).first().selectOption("recent");
  // The address of a site: its feeds to choose.
  await p.getByRole("button", { name: "Fonti", exact: true }).click();
  await p.getByPlaceholder(/^Indirizzo del sito o del feed/).fill("www.sito.example");
  await p.getByRole("button", { name: "Prova e aggiungi" }).click();
  await p.getByText("Questo sito ha questi feed:").waitFor({ timeout: 3000 });
  await p.getByRole("button", { name: "Aggiungi", exact: true }).nth(1).click();
  await p.getByRole("button", { name: "Aggiunto" }).waitFor({ timeout: 2000 });
  await p.getByRole("button", { name: "Annulla" }).click();
  // ⋯ → Impostazioni delle Notizie: the morning digest on Finanza e mercati at 07:30.
  await p.locator('button[title="Categorie: aggiungi, esporta, importa"]:visible').first().click();
  await p.getByText("Impostazioni delle Notizie…").click();
  await p.getByText("Specchietto del mattino", { exact: true }).click();
  await p.locator('input[type="time"]').fill("07:30");
  await p.locator("label:visible").filter({ hasText: /^\s*Finanza e mercati\s*$/ }).first().click();
  await p.getByText("sempre, quando apri un articolo").click();
  await p.getByRole("button", { name: "Salva", exact: true }).last().click();
  await p.getByText("Impostazioni delle Notizie salvate").waitFor({ timeout: 3000 });
  const m = await p.evaluate(() => window.__newsSettings?.morning);
  if (!m?.enabled || m.time !== "07:30" || !m.categories.includes("c-finanza")) throw new Error("impostazioni del mattino: " + JSON.stringify(m));
  if ((await p.evaluate(() => window.__newsSettings?.clean)) !== "auto") throw new Error("«Ripulisci» sempre non salvato");
  // The morning card opens the digests of the category.
  await p.evaluate(() => (window.__ev?.["news:morning"] || []).forEach((h) => window.__cbs[h]?.({ event: "news:morning", id: 1, payload: { categories: [{ id: "c-finanza", name: "Finanza e mercati" }], errors: [] } })));
  await p.getByText("Pronto: Finanza e mercati").waitFor({ timeout: 3000 });
  await p.getByRole("button", { name: "Apri", exact: true }).click();
  await p.getByRole("button", { name: "Riassumi", exact: true }).waitFor({ timeout: 3000 });
  // «Sempre»: the article opened is cleaned by itself (narrow: the digest covers the list).
  if (!(await p.locator("div.group:visible", { hasText: "Gas prices fall" }).count())) await p.locator('button[title^="Nascondi il pannello"]:visible').first().click();
  await p.locator("div.group:visible", { hasText: "Gas prices fall" }).first().click();
  await p.locator("[data-news-cleaned]").first().waitFor({ timeout: 5000 });
  await p.locator(`button[title="Chiudi il lettore (torna agli specchietti)"]:visible, button[title="Torna all'elenco"]:visible`).first().click();
});
await step("Menu di sinistra: nascosti, cartella tua, voci e comando rapido (conferma su produzione)", async () => {
  const side = p.locator("aside").first();
  const menu = p.getByRole("menu");
  const right = (loc) => loc.click({ button: "right" });
  if (!(await side.locator('[data-sb-tool="home"]').count())) await p.locator('button[title^="Mostra server"]').click();
  // Note hidden, then shown again from «Mostra nascosti».
  await right(side.locator('[data-sb-tool="notes"]'));
  await menu.getByText("Nascondi dal menu").click();
  if (await side.locator('[data-sb-tool="notes"]').count()) throw new Error("Note ancora nel menu");
  await right(side.locator('[data-sb-tool="home"]'));
  await menu.getByText(/^Mostra nascosti/).hover();
  await p.getByRole("menuitem", { name: "Note", exact: true }).click();
  await side.locator('[data-sb-tool="notes"]').waitFor({ timeout: 2000 });
  // A folder of the user.
  await right(side.locator('[data-sb-tool="home"]'));
  await menu.getByText("Nuova cartella…").click();
  await p.getByRole("textbox").last().fill("Clienti di prova");
  await p.getByRole("button", { name: "Crea", exact: true }).click();
  await side.getByText("Clienti di prova", { exact: true }).waitFor({ timeout: 2000 });
  // A resource as a shortcut.
  await right(side.getByText("Report", { exact: true }).first());
  await menu.getByText("Aggiungi al menu di sinistra").click();
  await side.locator('[data-sb-item="pane"]').filter({ hasText: "Report" }).waitFor({ timeout: 2000 });
  // A quick command: run in the Terminal's own way; on production it asks first.
  const addCmd = async (server) => {
    await right(side.locator('[data-sb-tool="home"]'));
    await menu.getByText("Aggiungi una voce").hover();
    await p.getByRole("menuitem", { name: /^Comando rapido/ }).click();
    await p.locator("select:visible").last().selectOption({ label: server });
    await p.getByRole("button", { name: "Avanti", exact: true }).click();
    await p.getByRole("button", { name: "Aggiungi", exact: true }).click();
  };
  await p.evaluate(() => (window.__typed = ""));
  await addCmd("cliente C");
  await side.locator('[data-sb-item="cmd"]').filter({ hasText: "cliente C" }).click();
  await p.waitForFunction(() => (window.__typed || "").includes("df -h\r"), null, { timeout: 5000 });
  await p.evaluate(() => (window.__typed = ""));
  await addCmd("demo produzione");
  await side.locator('[data-sb-item="cmd"]').filter({ hasText: "demo produzione" }).click();
  // As from ⌘K: the command is confirmed, then (no terminal open there yet) the production shell too.
  await p.getByText("PRODUZIONE — Eseguire il comando?").waitFor({ timeout: 5000 });
  if ((await p.evaluate(() => window.__typed || "")).includes("df -h")) throw new Error("eseguito prima della conferma");
  await p.getByRole("button", { name: "Esegui", exact: true }).click();
  const openTerm = p.getByRole("button", { name: "Apri il terminale", exact: true });
  await openTerm.waitFor({ timeout: 3000 }).then(() => openTerm.click(), () => {});
  await p.waitForFunction(() => (window.__typed || "").includes("df -h\r"), null, { timeout: 5000 });
  // Back to the default menu (it asks: there are folders and shortcuts of the user).
  await right(side.locator('[data-sb-tool="home"]'));
  await menu.getByText("Ripristina il menu predefinito…").click();
  await p.getByRole("button", { name: "Ripristina", exact: true }).click();
  await p.waitForTimeout(300);
  if ((await side.locator("[data-sb-item]").count()) || (await side.getByText("Clienti di prova", { exact: true }).count())) throw new Error("menu non ripristinato");
});
await step("Elenco dei server: filtro e workspace nascosto", async () => {
  const side = p.locator("aside").first();
  const menu = p.getByRole("menu");
  const all = await side.locator("[data-sl-srv]").count();
  await side.locator('button[title^="Elenco dei server"]').click();
  await menu.getByText(/^Mostra: /).hover();
  await p.getByRole("menuitem", { name: "Solo produzione" }).click();
  await side.getByText("Solo produzione", { exact: true }).waitFor({ timeout: 2000 });
  const prod = await side.locator("[data-sl-srv]").count();
  if (!(prod > 0 && prod < all)) throw new Error(`filtro: ${prod} di ${all}`);
  await side.locator('button[title="Mostra tutti i server"]').click();
  await side.locator('[data-sl-ws="cliente B"] [role=button]').first().click({ button: "right" });
  await menu.getByText("Nascondi il workspace").click();
  await side.getByText("1 workspace nascosto · mostra").waitFor({ timeout: 2000 });
  if (await side.locator('[data-sl-ws="cliente B"]').count()) throw new Error("workspace ancora visibile");
  await side.locator('button[title^="Elenco dei server"]').click();
  await menu.getByText(/^Workspace nascosti/).hover();
  await p.getByRole("menuitem", { name: "Rimetti «cliente B»" }).click();
  await side.locator('[data-sl-ws="cliente B"]').waitFor({ timeout: 2000 });
});
await step("Indagini del team: numero nella barra, dialogo «aperta da», «Solo le mie» nella Panoramica", async () => {
  await p.keyboard.press("Escape");
  await p.evaluate(() => {
    const at = new Date().toISOString();
    const base = { serverId: "srvA", serverName: "demo produzione", created: at, updatedAt: at, mask: true, guide: "", outcome: "", images: [], events: [], published: true };
    window.__inv = [
      { ...base, id: "inv-team", title: "Ordini fermi da ieri", text: "••• scrive: ordini fermi", sentText: "••• scrive: ordini fermi", status: "aperta", by: "Mario", remote: true },
      { ...base, id: "inv-mia", title: "Etichette sbagliate", text: "testo", sentText: "testo", status: "chiusa", by: "io", remote: false },
    ];
    window.dispatchEvent(new Event("connector:investigations-changed"));
  });
  const side = p.locator("aside").first();
  const badge = side.locator('[title^="Un\'indagine aperta dai colleghi"]').first();
  await badge.waitFor({ timeout: 3000 });
  await badge.click();
  const dlg = p.getByRole("dialog", { name: "Indagine" });
  await dlg.getByText("aperta da Mario").waitFor({ timeout: 3000 });
  // demo produzione has three apps: «Tutte le app» is offered.
  if ((await dlg.locator('select[aria-label="App Laravel"] option[value="*"]').count()) !== 1) throw new Error("manca «Tutte le app» nell'indagine");
  await dlg.getByText("il testo originale resta sul suo Mac", { exact: false }).waitFor({ timeout: 2000 });
  await dlg.locator('button[title="Chiudi"]').click();
  await p.evaluate(() => { window.__inv = window.__inv.filter((i) => !i.remote); window.dispatchEvent(new Event("connector:investigations-changed")); });
  await p.waitForTimeout(300);
  if (await side.locator('[title^="Un\'indagine aperta dai colleghi"]').count()) throw new Error("numero rimasto dopo la chiusura");
});
await step("Richieste da helpdesk: pillola, «La prendo io» con l'indagine compilata, presa da un collega, «Lascia»", async () => {
  await p.keyboard.press("Escape");
  await p.evaluate(() => {
    const at = new Date().toISOString();
    const base = { fromDomain: "vega.example", from: "Luca", text: "Il lavoro 58796 della M12 non è in export_jobs. Luca, 3•• •••••67", support: true, serverId: "srvA", serverName: "demo produzione", confidence: "alta", alternatives: [], urgent: false, messages: 1, lastAt: at, received: at, updatedAt: at, classifiedBy: "Mario", takenBy: "", takenAt: "", investigation: null, dismissedBy: "", dirty: false, summary: "Lavoro non arrivato in export_jobs" };
    window.__hd = [
      { ...base, id: "req-1", messageId: "a1@vega.example", subject: "M12 lavoro 58796", title: "M12: lavoro 58796 mancante", status: "attesa" },
      { ...base, id: "req-2", messageId: "b1@orione.example", fromDomain: "orione.example", subject: "API dati macchine", title: "API dati macchine senza dati", status: "attesa", urgent: true },
    ];
    (window.__ev?.["helpdesk:changed"] || []).forEach((h) => window.__cbs?.[h]?.({ event: "helpdesk:changed", id: 1, payload: { new: [], taken: [] } }));
  });
  const pills = p.locator("[data-helpdesk-pills]");
  await pills.getByText("M12: lavoro 58796 mancante").waitFor({ timeout: 3000 });
  await pills.getByText("API dati macchine senza dati").waitFor({ timeout: 2000 });
  // A colleague takes the second one: it leaves the pills and the user is told.
  await p.evaluate(() => {
    Object.assign(window.__hd[1], { status: "presa", takenBy: "Mario" });
    (window.__ev?.["helpdesk:changed"] || []).forEach((h) => window.__cbs?.[h]?.({ event: "helpdesk:changed", id: 1, payload: { new: [], taken: [window.__hd[1]] } }));
  });
  await p.getByText("Mario ha preso «API dati macchine senza dati»", { exact: false }).first().waitFor({ timeout: 3000 });
  await p.waitForTimeout(200);
  if (await pills.getByText("API dati macchine senza dati").count()) throw new Error("pillola rimasta dopo la presa del collega");
  await pills.getByRole("button", { name: "La prendo io" }).first().click();
  const dlg = p.getByRole("dialog", { name: "Indagine" });
  await dlg.getByText("Dalla richiesta di Luca a helpdesk", { exact: false }).waitFor({ timeout: 3000 });
  if ((await dlg.locator("input.field").first().inputValue()) !== "M12: lavoro 58796 mancante") throw new Error("titolo non compilato");
  if (!(await dlg.locator("textarea").first().inputValue()).includes("58796")) throw new Error("testo non compilato");
  const srvPick = dlg.locator("[data-server-select]");
  if ((await srvPick.getAttribute("data-server-select")) !== "srvA") throw new Error("server non scelto");
  // The servers' list has a search box: typing filters, Invio picks.
  const searchServer = async (q, id) => {
    await srvPick.locator("button").first().click();
    await srvPick.locator("input").fill(q);
    if ((await srvPick.locator('[role="option"]').count()) !== 1) throw new Error(`ricerca dei server «${q}»: ${await srvPick.locator('[role="option"]').allTextContents()}`);
    await srvPick.locator("input").press("Enter");
    if ((await srvPick.getAttribute("data-server-select")) !== id) throw new Error(`server «${q}» non scelto`);
  };
  await searchServer("client", "srvC");
  await searchServer("produzione", "srvA");
  await p.waitForFunction(() => [...document.querySelectorAll('[role="dialog"] select.field')].some((s) => s.value === "mac"), null, { timeout: 3000 }).catch(() => { throw new Error("Claude Code del Mac non scelto di serie"); });
  if (await pills.count()) throw new Error("pillola rimasta dopo «La prendo io»");
  await dlg.getByRole("button", { name: "Lascia" }).click();
  await p.waitForTimeout(300);
  if (!(await pills.getByText("M12: lavoro 58796 mancante").count())) throw new Error("pillola non tornata dopo «Lascia»");
  // With the mail in Gmail: the rules left out a logo, Claude a social icon and the signature.
  const px = (c) => { const k = document.createElement("canvas"); k.width = k.height = 4; const x = k.getContext("2d"); x.fillStyle = c; x.fillRect(0, 0, 4, 4); return k.toDataURL("image/png"); };
  await p.evaluate((imgs) => {
    const body = "Buongiorno,\nil lavoro 58796 non è in export_jobs.\nCordiali saluti\nGiorgio Bianchi\nTel 0521 123456";
    window.__gmail = { id: "t-58796", subject: "M12 lavoro 58796", text: `Da: Giorgio <g@vega.example> · 09/12/2026 10:12\n\n${body}`, senders: ["g@vega.example"], skipped: [], link: "", messages: [{ from: "Giorgio <g@vega.example>", when: "09/12/2026 10:12", body }],
      images: [{ name: "errore.png", mime: "image/png", dataUrl: imgs[0] }, { name: "logo.png", mime: "image/png", dataUrl: imgs[1], discarded: "banner o logo" }, { name: "linkedin.png", mime: "image/png", dataUrl: imgs[2] }] };
    window.__mailClean = { text: "Da: Giorgio <g@vega.example> · 09/12/2026 10:12\n\nBuongiorno,\nil lavoro 58796 non è in export_jobs.", discard: [null, null, "icona social"], signatures: 1 };
    Object.assign(window.__hd[0], { status: "attesa", takenBy: "" });
    (window.__ev?.["helpdesk:changed"] || []).forEach((h) => window.__cbs?.[h]?.({ event: "helpdesk:changed", id: 1, payload: { new: [], taken: [] } }));
  }, [await p.evaluate(px, "red"), await p.evaluate(px, "blue"), await p.evaluate(px, "green")]);
  await pills.getByRole("button", { name: "La prendo io" }).first().click();
  await dlg.locator("[data-mail-clean]").getByText("Tolte una firma · 2 immagini scartate", { exact: false }).waitFor({ timeout: 4000 });
  if ((await dlg.locator("textarea").first().inputValue()).includes("Tel 0521")) throw new Error("firma non tolta");
  if ((await dlg.locator('[data-shot="scartata"]').count()) !== 2 || (await dlg.locator('[data-shot="tenuta"]').count()) !== 1) throw new Error("immagini scartate sbagliate");
  await dlg.locator('[data-shot="scartata"]').first().getByRole("button", { name: "Rimetti" }).click();
  if ((await dlg.locator('[data-shot="tenuta"]').count()) !== 2) throw new Error("Rimetti non ha rimesso l'immagine");
  await dlg.getByRole("button", { name: "Ripristina la mail originale" }).click();
  if (!(await dlg.locator("textarea").first().inputValue()).includes("Tel 0521") || (await dlg.locator('[data-shot="tenuta"]').count()) !== 2 || (await dlg.locator('[data-shot="scartata"]').count()) !== 1) throw new Error("mail originale non ripristinata (le icone delle regole restano in fondo)");
  await dlg.locator('button[title="Chiudi"]').click();
  // The customer wrote again with another subject: «Unisci a…» on its pill; the investigation reads both conversations.
  await p.evaluate(() => {
    const at = new Date().toISOString();
    window.__hd = [
      { ...window.__hd[0], status: "attesa", takenBy: "", investigation: null, followups: [] },
      { ...window.__hd[0], id: "req-3", messageId: "c1@vega.example", subject: "Ecco il file", title: "Allegato del lavoro 58796", status: "attesa", received: at, lastAt: at, followups: [] },
    ];
    (window.__ev?.["helpdesk:changed"] || []).forEach((h) => window.__cbs?.[h]?.({ event: "helpdesk:changed", id: 1, payload: { new: [], taken: [] } }));
  });
  const third = pills.locator('[role="status"]').filter({ hasText: "Allegato del lavoro 58796" });
  await third.getByRole("button", { name: "Unisci a…" }).click();
  const md = p.locator("form").filter({ hasText: "Unisci «Allegato del lavoro 58796»" });
  await md.waitFor({ timeout: 3000 });
  if ((await md.locator("select").inputValue()) !== "req-1") throw new Error("destinazione non proposta");
  await md.getByRole("button", { name: "Unisci" }).click();
  await p.getByText("Unita a «M12: lavoro 58796 mancante»", { exact: false }).first().waitFor({ timeout: 3000 });
  await p.waitForTimeout(300);
  if (await pills.getByText("Allegato del lavoro 58796").count()) throw new Error("pillola rimasta dopo «Unisci a…»");
  await pills.getByText("2 mail", { exact: false }).waitFor({ timeout: 2000 });
  await pills.getByRole("button", { name: "La prendo io" }).first().click();
  await dlg.getByText("Dalla richiesta di Luca a helpdesk", { exact: false }).waitFor({ timeout: 3000 });
  await p.waitForFunction(() => JSON.stringify(window.__threadMore) === JSON.stringify(["t-58796-seguito"]), null, { timeout: 3000 }).catch(async () => { throw new Error(`indagine senza la seconda conversazione: ${JSON.stringify(await p.evaluate(() => window.__threadMore))}`); });
  await dlg.locator('button[title="Chiudi"]').click();
  await p.evaluate(() => { window.__gmail = undefined; window.__mailClean = undefined; window.__hd = []; (window.__ev?.["helpdesk:changed"] || []).forEach((h) => window.__cbs?.[h]?.({ event: "helpdesk:changed", id: 1, payload: { new: [], taken: [] } })); });
});
await step("Prompt di un progetto: controlli, @file, suggerimenti, Intervista, invio solo con Claude Code in primo piano", async () => {
  await p.evaluate(async () => {
    const { setSetting } = await import("/src/lib/settings.ts");
    setSetting("projectsView", true);
    setSetting("projectsDevServer", "f1");
    setSetting("aiConsent", true);
    setSetting("promptHints", true);
    window.__projects = [{ id: "p1", name: "Acme", kind: "cliente", devPath: "~/projects/acme", servers: [], active: false, openedAt: 0, notes: "" }];
    const { openPromptsOf } = await import("/src/lib/prompts.ts");
    openPromptsOf("p1");
  });
  await p.getByRole("button", { name: "Nuovo prompt" }).first().click({ timeout: 8000 });
  const ed = p.locator(".cm-content:visible").first();
  await ed.click();
  // Enter goes on with the list by itself: the points after the first are typed without «- ».
  await p.keyboard.type("- migliora la lista dei clienti\nquesto deve filtrare anche gli archiviati e ordinarli per data di creazione, e non usare jQuery per farlo nel codice nuovo\nvedi @src/Cl");
  await p.locator(".cm-tooltip-autocomplete").getByText("src/ClientList.tsx").waitFor({ timeout: 3000 });
  await p.keyboard.press("Enter");
  await p.getByText("Parole vaghe", { exact: true }).waitFor({ timeout: 3000 });
  await p.getByText("Come si verifica", { exact: true }).waitFor({ timeout: 3000 });
  if (await p.getByText("File o punti del codice", { exact: true }).count()) throw new Error("il file citato con @ non conta");
  await p.waitForFunction(() => document.querySelectorAll(".cm-lintRange-info").length >= 2, null, { timeout: 3000 }).catch(async () => {
    throw new Error(`«questo» e «non usare» non sottolineati: ${await p.locator(".cm-lintRange-info").count()}`);
  });
  // Claude's suggestion, when typing stops (always Haiku).
  const hint = p.getByText("Gli archiviati si vedono anche nella ricerca?", { exact: false });
  await hint.waitFor({ timeout: 8000 });
  const req = await p.evaluate(() => window.__aiRequests.filter((r) => r.task === "promptHints").at(-1));
  if (req.model !== "haiku" || !req.context.includes("CLAUDE.md") || !req.context.includes("src/ClientList.tsx")) throw new Error("richiesta dei suggerimenti: " + JSON.stringify(req).slice(0, 200));
  await p.getByRole("button", { name: "Aggiungi", exact: true }).first().click();
  await ed.getByText("Gli archiviati compaiono anche nella ricerca", { exact: false }).waitFor({ timeout: 3000 });
  // The Intervista: an option, then a written answer.
  await p.getByRole("button", { name: "Intervista" }).click();
  await p.getByText("Chi può vedere gli archiviati?").waitFor({ timeout: 5000 });
  await p.getByRole("button", { name: "Solo gli admin" }).click();
  await p.getByText("Come verifico che funziona?").waitFor({ timeout: 3000 });
  await p.getByPlaceholder("La tua risposta", { exact: false }).fill("pnpm test e prova a mano");
  await p.getByRole("button", { name: "Aggiungi", exact: true }).first().click();
  await p.getByText("Domande finite", { exact: false }).waitFor({ timeout: 3000 });
  await ed.getByText("Chi può vedere gli archiviati? Solo gli admin").waitFor({ timeout: 3000 });
  // A shell in front: nothing pasted, the prompt in the clipboard.
  await p.evaluate(() => { window.__activePane = { command: "zsh", inMode: false, shellMode: false }; window.__typed = ""; });
  await p.getByRole("button", { name: "Invia a Claude Code" }).click();
  await p.getByText("non c'è Claude Code in primo piano", { exact: false }).first().waitFor({ timeout: 3000 });
  await p.waitForTimeout(500);
  if (await p.evaluate(() => window.__typed)) throw new Error("incollato in una shell");
  // Claude Code in front: pasted into the project's tmux tab, the terminal in front.
  await p.evaluate(() => { window.__activePane = undefined; });
  await p.getByRole("button", { name: "Invia a Claude Code" }).click();
  await p.waitForFunction(() => (window.__typed || "").includes("## Chiarimenti"), null, { timeout: 5000 });
  const typed = await p.evaluate(() => window.__typed);
  if (!typed.startsWith("\x1b[200~- migliora la lista dei clienti") || !typed.endsWith("\x1b[201~")) throw new Error("non incollato come bracketed paste: " + JSON.stringify(typed.slice(0, 60)));
  if (await p.evaluate(() => window.__panesAsked) < 2) throw new Error("pane non controllato prima di incollare");
  await p.getByText("Prompt incollato in Claude Code", { exact: false }).first().waitFor({ timeout: 3000 });
  // A prompt is a note of kind «prompt» of its project; opened as ⌘K does, it comes back in its project, never in «Note».
  const saved = await p.evaluate(() => (window.__notes ?? []).find((n) => n.kind === "prompt"));
  if (!saved || saved.project !== "p1") throw new Error("prompt salvato: " + JSON.stringify(saved)?.slice(0, 120));
  await p.getByRole("button", { name: "Note", exact: true }).first().click();
  await p.getByRole("button", { name: "Invia a Claude Code" }).waitFor({ state: "hidden", timeout: 3000 });
  await p.evaluate(async (id) => { const { openNotes } = await import("/src/lib/notes.ts"); openNotes({ select: id }); }, saved.id);
  await p.getByRole("button", { name: "Invia a Claude Code" }).waitFor({ timeout: 5000 });
  await p.locator(".cm-content:visible").getByText("Chi può vedere gli archiviati? Solo gli admin").first().waitFor({ timeout: 3000 });
  await p.evaluate(async () => { const { setSetting } = await import("/src/lib/settings.ts"); setSetting("projectsView", false); window.__projects = []; });
});
await step("Prompt: modello, @funzione, Analizza, Sistema con «Tieni il mio», regola ripetuta in CLAUDE.md", async () => {
  await p.evaluate(async () => {
    const { setSetting } = await import("/src/lib/settings.ts");
    setSetting("projectsView", true);
    setSetting("projectsDevServer", "f1");
    setSetting("promptHints", false);
    setSetting("aiConsent", true);
    window.__projects = [{ id: "p1", name: "Acme", kind: "cliente", devPath: "~/projects/acme", servers: [], active: false, openedAt: 0, notes: "" }];
    const { openPromptsOf } = await import("/src/lib/prompts.ts");
    openPromptsOf("p1");
  });
  // From the «Bug» template: the cursor on its first <...>, replaced by what is typed.
  await p.locator("[data-prompt-templates]:visible").click({ timeout: 8000 });
  await p.getByRole("menuitem", { name: "Bug", exact: true }).click();
  const ed = p.locator(".cm-content:visible").first();
  await ed.getByText("Comportamento atteso", { exact: false }).waitFor({ timeout: 3000 });
  await p.waitForTimeout(200);
  await p.keyboard.type("il login");
  await ed.getByText("Correggi il login.", { exact: true }).waitFor({ timeout: 3000 });
  // A definition with @: written with its file and line.
  await p.keyboard.press("ControlOrMeta+End");
  await p.keyboard.type("\nvedi @Clie");
  await p.locator(".cm-tooltip-autocomplete").getByText("app/Models/Client.php:12", { exact: false }).waitFor({ timeout: 3000 });
  await p.locator(".cm-tooltip-autocomplete li").filter({ hasText: "function · src/ClientList.tsx:5" }).click();
  await ed.getByText("vedi `ClientList` (src/ClientList.tsx:5)", { exact: false }).waitFor({ timeout: 3000 });
  // Analizza: the most serious first; a click selects the quote in the text.
  await p.getByRole("button", { name: "Analizza" }).click();
  const an = p.locator("[data-prompt-analysis]");
  await an.getByText("Non dice quale login").waitFor({ timeout: 5000 });
  if (!(await an.locator("li").first().innerText()).includes("Non dice quale login")) throw new Error("i problemi non sono in ordine di gravità");
  await an.getByText("Non dice quale login").click();
  const sel = await p.evaluate(() => document.getSelection()?.toString());
  if (sel !== "il login") throw new Error("citazione non selezionata: " + sel);
  await an.getByRole("button", { name: "Aggiungi" }).click();
  await ed.getByText("Il login è quello di <pagina>.", { exact: false }).waitFor({ timeout: 3000 });
  // Sistema: changes from the draft, one block put back, then applied.
  await p.getByRole("button", { name: "Sistema" }).click();
  await p.getByRole("button", { name: "Applica" }).waitFor({ timeout: 8000 });
  const reverts = p.locator(".cm-connector-revert:visible");
  const before = await reverts.count();
  if (!before) throw new Error("nessun blocco da tenere");
  await reverts.first().dispatchEvent("mousedown");
  await p.waitForFunction((n) => document.querySelectorAll(".cm-connector-revert").length < n, before, { timeout: 3000 });
  await p.getByRole("button", { name: "Applica" }).click();
  await p.locator(".cm-content:visible").first().getByText("Un test che fallisce prima e passa dopo", { exact: false }).waitFor({ timeout: 3000 });
  if (await p.getByRole("button", { name: "Applica" }).count()) throw new Error("revisione ancora aperta");
  // The same rule in three prompts of the project: proposed for CLAUDE.md, then gone from the list.
  await p.evaluate(async () => {
    const at = new Date().toISOString();
    const mk = (i) => ({ id: `rp${i}`, kind: "prompt", project: "p1", title: `Regole ${i}`, body: `Fai la cosa ${i}.\n- compila sempre con il limite di memoria`, tags: [], pinned: false, done: false, doneAt: null, remindAt: null, reminded: false, meetingAt: null, attendees: [], createdAt: at, updatedAt: at });
    window.__notes = [...(window.__notes ?? []), mk(1), mk(2), mk(3)];
    const { reloadNotes } = await import("/src/lib/notes.ts");
    await reloadNotes();
  });
  const rules = p.locator("[data-prompt-rules]");
  await rules.getByText("compila sempre con il limite di memoria").waitFor({ timeout: 5000 });
  await rules.getByText("in 3 prompt").waitFor({ timeout: 2000 });
  await rules.getByRole("button", { name: "Aggiungi a CLAUDE.md" }).click();
  await p.getByRole("button", { name: "Aggiungi", exact: true }).last().click();
  await p.waitForFunction(() => JSON.stringify(window.__claudeAppend) === JSON.stringify(["compila sempre con il limite di memoria"]), null, { timeout: 3000 });
  await rules.waitFor({ state: "detached", timeout: 5000 });
  await p.evaluate(async () => { const { setSetting } = await import("/src/lib/settings.ts"); setSetting("projectsView", false); window.__projects = []; });
});
await step("Prompt liberi: pagina nel menu, modello, Sistema, invio al Claude Code del Mac, aggancio a un progetto e ritorno", async () => {
  await p.evaluate(async () => {
    const { setSetting } = await import("/src/lib/settings.ts");
    setSetting("projectsView", true);
    setSetting("projectsDevServer", "f1");
    setSetting("promptHints", false);
    setSetting("aiConsent", true);
    window.__projects = [{ id: "p1", name: "Acme", kind: "cliente", devPath: "~/projects/acme", servers: [], active: false, openedAt: 0, notes: "" }];
    window.__localClaude = true;
    const now = Date.now();
    const at = new Date().toISOString();
    window.__notes = [...(window.__notes ?? []), { id: "pp1", kind: "prompt", project: "p1", title: "Del progetto", body: "Fai la cosa del progetto.", tags: [], pinned: false, done: false, doneAt: null, remindAt: null, reminded: false, meetingAt: null, attendees: [], createdAt: at, updatedAt: at }];
    const { reloadNotes } = await import("/src/lib/notes.ts");
    await reloadNotes();
    window.__claudeSessions = [];
    // Sent by the hooks of the plugin, as `claude-sessions`.
    window.__setClaude = (state) => {
      // Claude Code in the tabs of Questo Mac asks for bracketed paste, as the real one does.
      if (state) for (const t of Object.values(window.__terms || {})) if (t.local) t.send?.("\x1b[?2004h");
      window.__claudeSessions = state ? [{ id: "cs1", cwd: "/Users/utente/progetti/sito", project: "sito", branch: "main", title: "Home nuova", state, since: now, lastEvent: now, message: null, pids: [4242, 5100], tmux: null }] : [];
      (window.__ev?.["claude-sessions"] || []).forEach((h) => window.__cbs?.[h]?.({ event: "claude-sessions", id: 1, payload: window.__claudeSessions }));
    };
  });
  // The voice in the sidebar.
  await p.getByRole("button", { name: "Prompt", exact: true }).first().click({ timeout: 5000 });
  await p.getByRole("heading", { name: "Prompt" }).waitFor({ timeout: 5000 });
  // A free prompt from a template: no git, no rules, no @.
  await p.locator("[data-prompt-templates]:visible").first().click();
  await p.getByRole("menuitem", { name: "Indagine", exact: true }).click();
  const ed = p.locator(".cm-content:visible").first();
  await p.waitForTimeout(200);
  await p.keyboard.type("la home lenta");
  await ed.getByText("la home lenta", { exact: false }).waitFor({ timeout: 3000 });
  if (await p.locator("label:visible", { hasText: "Includi stato git" }).count()) throw new Error("stato git in un prompt libero");
  // «Nei progetti»: under the list, or in the menu of the prompts when the page is narrow.
  await p.waitForFunction(() => [...document.querySelectorAll("[data-prompts-in-projects]")].some((el) => el.textContent.includes("Acme")), null, { timeout: 3000 });
  // Sistema works without a project.
  await p.getByRole("button", { name: "Sistema" }).click();
  await p.getByRole("button", { name: "Applica" }).click({ timeout: 8000 });
  await p.locator(".cm-content:visible").first().getByText("Un test che fallisce prima e passa dopo", { exact: false }).waitFor({ timeout: 3000 });
  // No Claude Code in a tab of Questo Mac yet: «Apri Claude Code…» starts one in the chosen folder.
  await p.evaluate(() => (window.__typed = ""));
  await p.getByRole("button", { name: "Apri Claude Code…" }).click({ timeout: 3000 });
  await p.waitForFunction(() => (window.__typed || "").includes("claude\r"), null, { timeout: 8000 });
  // A tab of Questo Mac with a Claude Code: pasted there, as a bracketed paste.
  await p.evaluate(async () => {
    const { navigate } = await import("/src/lib/nav.ts");
    navigate({ type: "terminal", connId: "local" });
  });
  await p.waitForTimeout(800);
  await p.evaluate(async () => {
    const { openFreePrompts } = await import("/src/lib/prompts.ts");
    openFreePrompts();
  });
  await p.waitForTimeout(300);
  await p.evaluate(() => window.__setClaude("permission"));
  await p.locator("[data-prompt-mac]").waitFor({ timeout: 8000 });
  await p.evaluate(() => (window.__typed = ""));
  await p.getByRole("button", { name: "Invia a Claude Code" }).click();
  await p.getByText("aspetta un permesso: rispondi prima", { exact: false }).first().waitFor({ timeout: 5000 });
  if ((await p.evaluate(() => window.__typed)) !== "") throw new Error("incollato mentre aspetta un permesso");
  await p.evaluate(() => window.__setClaude("waiting"));
  const mac = p.locator("[data-prompt-mac]");
  await mac.waitFor({ timeout: 8000 });
  if (!(await mac.innerText()).includes("sito · Home nuova")) throw new Error("sessione del Mac: " + (await mac.innerText()));
  await p.evaluate(() => (window.__typed = ""));
  await p.getByRole("button", { name: "Invia a Claude Code" }).click();
  await p.waitForFunction(() => (window.__typed || "").includes("\x1b[200~") && window.__typed.includes("Un test che fallisce prima e passa dopo"), null, { timeout: 8000 });
  // A shell in front instead: not pasted.
  await p.evaluate(async () => {
    window.__fg = "zsh";
    window.__typed = "";
    const { openFreePrompts } = await import("/src/lib/prompts.ts");
    openFreePrompts();
  });
  await p.getByRole("button", { name: "Invia a Claude Code" }).click({ timeout: 8000 });
  await p.getByText("non c'è Claude Code in primo piano", { exact: false }).first().waitFor({ timeout: 5000 });
  if ((await p.evaluate(() => window.__typed)) !== "") throw new Error("incollato in una shell");
  await p.evaluate(() => (window.__fg = undefined));
  // Into a project: it leaves the page, «Apri» shows it in the project's tab; «Rendi libero» brings it back.
  const title = await p.locator(".cm-content:visible").first().evaluate((el) => el.textContent.slice(0, 20));
  await p.locator("[data-prompt-more]:visible").click();
  await p.getByRole("menuitem", { name: "Aggancia a un progetto" }).hover();
  await p.getByRole("menuitem", { name: "Acme", exact: true }).click();
  await p.getByRole("button", { name: "Apri" }).last().click({ timeout: 5000 });
  await p.locator(".cm-content:visible").first().getByText(title, { exact: false }).waitFor({ timeout: 8000 });
  await p.locator("[data-prompt-more]:visible").click();
  await p.getByRole("menuitem", { name: /Rendi libero/ }).click();
  await p.getByRole("button", { name: "Apri" }).last().click({ timeout: 5000 });
  await p.getByRole("heading", { name: "Prompt" }).waitFor({ timeout: 5000 });
  await p.locator(".cm-content:visible").first().getByText(title, { exact: false }).waitFor({ timeout: 5000 });
  // From Note: a free prompt opens this page.
  const id = await p.evaluate(() => window.__notes.find((n) => n.kind === "prompt" && !n.project)?.id);
  await p.evaluate(async (id) => {
    const { openTool } = await import("/src/lib/nav.ts");
    openTool("notes");
    const { openNotes } = await import("/src/lib/notes.ts");
    openNotes({ select: id });
  }, id);
  await p.getByRole("heading", { name: "Prompt" }).waitFor({ timeout: 5000 });
  await p.evaluate(async () => { const { setSetting } = await import("/src/lib/settings.ts"); setSetting("projectsView", false); window.__projects = []; window.__setClaude(null); window.__localClaude = false; });
});
await step("Comando proposto da un agente: «Rispondi…» manda un messaggio senza rifiutare", async () => {
  // A reload starts the mock again: the proposal goes in before the page's scripts.
  await p.addInitScript(() => {
    if (sessionStorage.getItem("test:ps1")) return;
    sessionStorage.setItem("test:ps1", "1");
    window.__pending = [{ id: "ps1", session: "s1", serverId: "f1", serverName: "demo produzione", production: false, agent: "claude", resource: "Shell del server", resourceId: "f1", dbKind: null, kind: "shell", reason: "Cerco chi chiama syncRedisMachine. Solo lettura.", schema: "/var/www/app", db: null, created: new Date().toISOString(), items: [{ text: "grep -rn syncRedisMachine app vendor | head", count: null, note: null, before: { timeout: 120, strict: false, class: "ask", maxAuto: 30 } }] }];
  });
  await p.reload();
  await p.getByRole("button", { name: "Rispondi…" }).click({ timeout: 8000 });
  const send = p.getByRole("button", { name: "Invia", exact: true });
  if (await send.isEnabled()) throw new Error("Invia attivo con il messaggio vuoto");
  await p.getByPlaceholder("Una domanda o una precisazione", { exact: false }).fill("perché anche vendor?");
  await send.click();
  await p.getByRole("button", { name: "Rispondi…" }).waitFor({ state: "detached", timeout: 3000 });
  const d = await p.evaluate(() => window.__decided);
  if (d?.id !== "ps1" || d.decision.approve !== false || d.decision.message !== "perché anche vendor?" || d.decision.reason !== null) throw new Error("decisione: " + JSON.stringify(d));
});
await step("Accesso chiesto dalla chat: «Rispondi…» in una finestra, senza rifiutare", async () => {
  await p.addInitScript(() => {
    if (sessionStorage.getItem("test:acc2")) return;
    sessionStorage.setItem("test:acc2", "1");
    window.__pending = [{ id: "acc2", session: "chat:1", serverId: "f1", serverName: "demo produzione", production: true, agent: "Assistente (chat)", resource: "demo produzione", resourceId: "f1", dbKind: null, kind: "access", reason: "Per leggere i log del worker.", schema: null, db: null, created: new Date().toISOString(), items: [] }];
  });
  await p.reload();
  await p.getByRole("button", { name: "Rispondi…" }).click({ timeout: 8000 });
  await p.locator("[data-dialog] textarea").fill("perché proprio la produzione?");
  await p.locator("[data-dialog]").getByRole("button", { name: "Invia" }).click();
  await p.getByRole("button", { name: "Rispondi…" }).waitFor({ state: "detached", timeout: 3000 });
  const d = await p.evaluate(() => window.__decided);
  if (d?.id !== "acc2" || d.decision.approve !== false || d.decision.message !== "perché proprio la produzione?") throw new Error("decisione: " + JSON.stringify(d));
});
await step("nessun errore nella pagina", async () => { if (errors.length) throw new Error(errors.slice(0, 5).join(" | ")); });
await browser.close();
await server.close();
process.exit(failed ? 1 : 0);
