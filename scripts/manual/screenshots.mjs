// Generates the screenshots of the user manual (docs/manuale/img) from the real UI with
// FAKE data (scripts/manual/mock.js replaces the Tauri backend: no database, no customer data).
//
//   pnpm docs:screenshots            (first time: pnpm exec playwright install chromium)
//
// Each shot is a small script of clicks; if the UI changes, adjust the steps here.
import { createServer } from "vite";
import { chromium } from "playwright";
import { fileURLToPath } from "node:url";
import path from "node:path";
import { readFileSync } from "node:fs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const out = path.join(root, "docs/manuale/img");
const only = process.argv.slice(2);
const version = JSON.parse(readFileSync(path.join(root, "package.json"), "utf8")).version;

const server = await createServer({ root, server: { port: 1430, strictPort: true }, logLevel: "error" });
await server.listen();
const browser = await chromium.launch();

const W = 1440;
const H = 880;

async function page() {
  const p = await browser.newPage({ viewport: { width: W, height: H }, colorScheme: "dark" });
  p.on("pageerror", (e) => console.error("  errore nella pagina:", e.message));
  await p.addInitScript({ path: path.join(root, "scripts/manual/mock.js") });
  // Screenshots show the app as used every day: no "updated to vX" notice.
  await p.addInitScript((v) => {
    try {
      localStorage.setItem("connector:lastSeenVersion", v);
    } catch {
      /* ignore */
    }
  }, version);
  await p.goto("http://localhost:1430/");
  await p.getByText("Demo MySQL").first().waitFor();
  return p;
}
const pause = (p, ms = 350) => p.waitForTimeout(ms);
// A round of monitoring checks (Dashboard → Controlla), so Host and the Panoramica show a state.
const checked = async (p) => {
  await p.getByRole("button", { name: "Dashboard" }).first().click();
  await p.getByRole("button", { name: /^(Ri)?[Cc]ontrolla$/ }).first().click();
  await pause(p, 800);
};
const mysql = async (p) => {
  await p.getByText("Demo MySQL").first().click();
  await pause(p);
};
const redis = async (p) => {
  await p.getByText("Demo Redis").first().click();
  await pause(p);
};

const shots = {
  async interfaccia(p) {
    await mysql(p);
    await p.getByText("jobs", { exact: true }).click();
    await pause(p, 500);
  },
  async server(p) {
    await checked(p);
    await p.locator("nav [role=button]", { hasText: "demo produzione" }).first().click();
    await pause(p, 500);
  },
  async connessione(p) {
    await mysql(p);
    await p.getByRole("button", { name: "Modifica" }).click();
    await pause(p);
  },
  async tabella(p) {
    await mysql(p);
    await p.getByText("jobs", { exact: true }).click();
    await pause(p, 400);
    // Filter from the cell context menu, as a user would.
    await p.locator("main").getByText("mqtt", { exact: true }).first().click({ button: "right" });
    await pause(p, 200);
    await p.getByText(/queue = /).first().click();
    await pause(p, 400);
    if (!(await p.getByRole("button", { name: "Applica" }).isVisible().catch(() => false))) {
      await p.getByRole("button", { name: /^Filtri/ }).click();
    }
    await pause(p);
  },
  async query(p) {
    await mysql(p);
    await p.getByTitle("Nuova query").click();
    await pause(p, 500);
    await p.locator(".cm-content:visible").click();
    await p.keyboard.type("SELECT queue, COUNT(*) AS in_coda, FROM_UNIXTIME(MIN(created_at)) AS piu_vecchio\nFROM jobs\nGROUP BY queue\nORDER BY in_coda DESC;");
    await p.keyboard.press("Control+Enter");
    await pause(p, 600);
  },
  async struttura(p) {
    await mysql(p);
    await p.getByText("jobs", { exact: true }).click();
    await pause(p, 400);
    await p.getByRole("button", { name: "Struttura", exact: true }).click();
    await pause(p, 500);
  },
  async "cerca-struttura"(p) {
    await mysql(p);
    await p.getByRole("button", { name: "Cerca", exact: true }).first().click();
    await pause(p);
    await p.getByRole("button", { name: "Struttura" }).click();
    await p.locator("input[placeholder^='nome o testo']").fill("job");
    await p.keyboard.press("Enter");
    await pause(p, 500);
  },
  async utenti(p) {
    await mysql(p);
    await p.getByRole("button", { name: "Utenti" }).click();
    await pause(p, 500);
    await p.getByText("backup", { exact: true }).click();
    await pause(p, 600);
  },
  async dump(p) {
    await mysql(p);
    await p.getByRole("button", { name: "Dump" }).click();
    await pause(p, 400);
  },
  async laravel(p) {
    await p.getByText("demo produzione", { exact: true }).first().click();
    await pause(p, 400);
    await p.locator('[title^="App Laravel: stato e azioni"]:visible').first().click();
    await pause(p, 500);
    await p.locator('button:has-text("Scheduler"):visible').first().click();
    await pause(p, 600);
  },
  async host(p) {
    await checked(p);
    await mysql(p);
    await p.getByRole("button", { name: "Host" }).click();
    await pause(p, 800);
  },
  async git(p) {
    await p.getByText("demo produzione", { exact: true }).first().click();
    await p.locator("nav button:visible", { hasText: "File" }).first().click();
    await p.getByRole("button", { name: /main/ }).first().click();
    await p.getByText("queue.php", { exact: true }).first().click();
    await pause(p, 800);
  },
  async docker(p) {
    await p.getByText("demo produzione", { exact: true }).first().click();
    await p.locator("nav button:visible", { hasText: "Docker" }).first().click();
    await p.getByText("Senza progetto").waitFor();
    await p.locator("tr:visible", { hasText: "shop-worker-1" }).first().click();
    await pause(p, 800);
  },
  async code(p) {
    await mysql(p);
    await p.getByRole("button", { name: "Code e job falliti" }).click();
    await pause(p, 800);
  },
  async "redis-chiavi"(p) {
    await redis(p);
    await p.getByText("laravel_database_cache", { exact: true }).click();
    await p.getByText("settings", { exact: true }).click();
    await pause(p, 400);
  },
  async "redis-memoria"(p) {
    await redis(p);
    await p.getByRole("button", { name: "Memoria" }).click();
    await pause(p);
    await p.getByRole("button", { name: "Analizza" }).click();
    await pause(p, 600);
    const conferma = p.getByRole("button", { name: /Analizza|Conferma|Avvia/ }).last();
    if (await conferma.isVisible().catch(() => false)) await conferma.click().catch(() => {});
    await pause(p, 1200);
  },
  async mqtt(p) {
    await p.getByText("Broker MQTT").first().dblclick();
    await p.getByText("porta di sicurezza aperta").first().waitFor();
    await p.getByRole("button", { name: "Albero", exact: true }).click();
    await p.getByText("allarmi", { exact: true }).click();
    await p.getByPlaceholder("topic di pubblicazione").fill("fabbrica/linea1/comando");
    await p.getByPlaceholder(/payload, es/).fill('{"azione": "riavvia"}');
    await pause(p, 400);
  },
  async influxdb(p) {
    await p.getByText("InfluxDB", { exact: true }).first().dblclick();
    await p.getByText("oeeDataPoint", { exact: true }).first().click();
    await p.getByRole("button", { name: "oee", exact: true }).click();
    await p.locator("select").filter({ hasText: "Ultima ora" }).first().selectOption("-24h");
    await p.getByRole("button", { name: /^Esegui/ }).click();
    await p.getByText("macchina=M1 · sezione=presse", { exact: true }).first().waitFor();
    await p.mouse.move(900, 640);
    await pause(p, 400);
  },
  async api(p) {
    await mysql(p);
    await p.getByRole("button", { name: "API", exact: true }).first().click();
    await pause(p, 400);
    await p.locator("select", { hasText: "Nessun ambiente" }).selectOption({ label: "Demo" });
    await p.getByText("Elenco ordini", { exact: true }).first().click();
    await pause(p, 300);
    await p.getByRole("button", { name: "Invia", exact: true }).click();
    await p.getByText("200 OK").first().waitFor();
    await pause(p, 400);
  },
  async agenti(p) {
    await mysql(p);
    await p.getByRole("button", { name: "Terminale" }).first().click();
    await pause(p, 500);
    await p.keyboard.press("Enter"); // production confirmation
    await pause(p, 600);
    await p.getByRole("button", { name: "Agente" }).click();
    await p.getByText("Codex", { exact: true }).click();
    await pause(p, 400);
    await p.keyboard.press("Enter"); // «Codex su PRODUZIONE»
    await p.getByText(/5 chiamate/).waitFor();
    await p.getByRole("button", { name: "Chiamate" }).click();
    await pause(p, 500);
  },
  async "agenti-modifica"(p) {
    await mysql(p);
    await p.getByRole("button", { name: "Terminale" }).first().click();
    await pause(p, 500);
    await p.keyboard.press("Enter"); // production confirmation
    await pause(p, 600);
    await p.getByRole("button", { name: "Agente" }).click();
    await p.getByText("OpenCode", { exact: true }).click();
    await pause(p, 400);
    await p.keyboard.press("Enter"); // «OpenCode su PRODUZIONE»
    await p.getByRole("dialog", { name: /^Modifica proposta/ }).waitFor();
    await pause(p, 500);
  },
  async "agenti-menu"(p) {
    await mysql(p);
    await p.getByRole("button", { name: "Terminale" }).first().click();
    await pause(p, 500);
    await p.keyboard.press("Enter"); // production confirmation
    await pause(p, 600);
    await p.getByRole("button", { name: "Agente" }).click();
    await p.getByText("Installa Claude Code…").waitFor();
    await pause(p, 400);
  },
  async "agenti-file"(p) {
    await p.evaluate(() => (window.__proposalKind = "file"));
    await mysql(p);
    await p.getByRole("button", { name: "Terminale" }).first().click();
    await pause(p, 500);
    await p.keyboard.press("Enter"); // production confirmation
    await pause(p, 600);
    await p.getByRole("button", { name: "Agente" }).click();
    await p.getByText("OpenCode", { exact: true }).click();
    await pause(p, 400);
    await p.keyboard.press("Enter"); // «OpenCode su PRODUZIONE»
    await p.getByRole("dialog", { name: /^Modifica proposta/ }).waitFor();
    await pause(p, 800);
  },
  async "agenti-file-cambiati"(p) {
    await mysql(p);
    await p.getByRole("button", { name: "Terminale" }).first().click();
    await pause(p, 500);
    await p.keyboard.press("Enter"); // production confirmation
    await pause(p, 600);
    await p.getByRole("button", { name: "Agente" }).click();
    await p.getByText("Codex", { exact: true }).click();
    await pause(p, 400);
    await p.keyboard.press("Enter"); // «Codex su PRODUZIONE»
    await p.getByText(/5 chiamate/).waitFor();
    await p.getByRole("button", { name: /File cambiati \(2\)/ }).click();
    await p.getByText("StatoOrdine.vue", { exact: false }).first().click();
    await pause(p, 600);
  },
  async "agenti-indagine"(p) {
    await mysql(p);
    await p.getByRole("button", { name: "Terminale" }).first().click();
    await pause(p, 500);
    await p.keyboard.press("Enter"); // production confirmation
    await pause(p, 600);
    await p.getByRole("button", { name: "Agente" }).click();
    await p.getByText("Nuova indagine…", { exact: true }).click();
    const d = p.getByRole("dialog", { name: "Indagine" });
    await d.waitFor();
    await d.locator("textarea").first().fill(
      "Buongiorno,\nda stamattina l'ordine ORD-2026-1182 risulta ancora «in lavorazione» ma è stato spedito ieri pomeriggio (DDT 5531). Anche in dashboard la macchina M2 non aggiorna i pezzi. Vi allego la schermata dell'errore.\n\nGrazie, Mario Bianchi\nUfficio logistica · mario.bianchi@cliente-demo.it · 333 123 4567",
    );
    await d.locator("input[type=file]").setInputFiles(path.join(root, "docs/manuale/img/interfaccia.jpg"));
    await pause(p, 900);
  },
  async assistenza(p) {
    // The requests are read at start: set before loading the page again.
    await p.addInitScript(() => {
      const h = (n) => new Date(Date.now() - n * 3600_000).toISOString();
      const inv = (id, serverId, serverName, title, status, hours, outcome, extra = {}) => ({ id, serverId, serverName, title, status, created: h(hours), updatedAt: h(hours), text: "", sentText: title, mask: true, guide: "", outcome, reply: "", tone: "", images: [], events: [], by: "", published: false, remote: false, ...extra });
      window.__inv = [
        inv("i1", "srvA", "demo produzione", "Ordine ORD-2026-1182 ancora «in lavorazione»", "aperta", 3, ""),
        inv("i2", "srvA", "demo produzione", "Cambio password degli operatori", "chiusa", 30, "Spiegato il Reset Password dal menu della scheda utente; nessuna correzione", { request: "r9" }),
        inv("i3", "srvA", "demo produzione", "Pezzi della M2 fermi in dashboard", "chiusa", 120, "Lock Redis production:line2 rimasto dopo il riavvio: tolto, job ripartiti", { by: "Anna", remote: true }),
        inv("i4", "srvA", "demo produzione", "Export verso il gestionale in errore", "chiusa", 500, "Token API scaduto: rinnovato e job falliti rilanciati"),
      ];
      const req = (id, title, status, hours, from, summary, extra = {}) => ({ id, messageId: `${id}@cliente-demo.it`, received: h(hours), lastAt: h(hours), from, fromDomain: "cliente-demo.it", subject: title, title, summary, text: summary, support: true, serverId: "srvA", serverName: "demo produzione", confidence: "alta", alternatives: [], urgent: false, messages: 1, followups: [], status, mergedInto: "", classifiedBy: "mario", takenBy: "", takenAt: "", investigation: null, dismissedBy: "", updatedAt: h(hours), dirty: false, ...extra });
      window.__hd = [
        req("r1", "Etichette del magazzino stampate due volte", "attesa", 1, "Giulia Verdi", "Ogni etichetta del reparto spedizioni esce doppia da stamattina", { urgent: true }),
        req("r2", "Richiesta nuovo utente per il turno di notte", "attesa", 5, "Luca Neri", "Chiede un utente per il nuovo operatore del turno di notte"),
        req("r3", "Newsletter fornitore", "scartata", 26, "Fornitore Srl", "Offerta commerciale", { support: false }),
      ];
    });
    await p.reload();
    await p.getByText("Demo MySQL").first().waitFor();
    await p.getByRole("button", { name: "Assistenza" }).first().click();
    await pause(p, 700);
  },
  async home(p) {
    for (const name of ["Broker MQTT", "Report", "Demo Redis"]) {
      await p.locator("nav").getByText(name, { exact: true }).first().click();
      await pause(p, 300);
    }
    await p.getByRole("button", { name: "Home", exact: true }).first().click();
    await pause(p, 600);
  },
  async "questo-mac"(p) {
    await p.getByRole("button", { name: "Questo Mac" }).first().click();
    await p.locator(".xterm").first().waitFor();
    await pause(p, 800);
  },
  async testi(p) {
    await p.getByRole("button", { name: "Questo Mac" }).first().click();
    await p.getByRole("button", { name: "Testi", exact: true }).first().click();
    await p.getByRole("button", { name: /Nuovo testo/ }).first().click();
    await p.locator(".cm-content:visible").first().click();
    await p.keyboard.type("SELECT id, nome FROM clienti WHERE attivo = 1 ORDER BY nome;\n");
    await p.locator("select").filter({ hasText: "Testo" }).last().selectOption("sql");
    await p.getByRole("button", { name: /Formatta/ }).click();
    await pause(p, 600);
  },
  async note(p) {
    await p.getByRole("button", { name: "Note", exact: true }).first().click();
    await p.getByText("Stand-up progetto").first().click();
    await pause(p, 600);
  },
  async notizie(p) {
    await p.evaluate(() => localStorage.setItem("news:category", JSON.stringify("c-finanza")));
    await p.getByRole("button", { name: "Notizie", exact: true }).first().click();
    await p.getByText("Piazza Affari chiude in rialzo").first().waitFor();
    await p.getByRole("button", { name: "Riassumi", exact: true }).first().click();
    await p.getByRole("button", { name: "Usa l'Assistente" }).click({ timeout: 2000 }).catch(() => {});
    await p.getByText("Wall Street apre poco mossa").first().waitFor({ timeout: 15000 });
    await pause(p, 600);
  },
  async "notizie-lettore"(p) {
    await p.evaluate(() => localStorage.setItem("news:category", JSON.stringify("c-finanza")));
    await p.getByRole("button", { name: "Notizie", exact: true }).first().click();
    await p.locator("div.group", { hasText: "Piazza Affari chiude in rialzo" }).first().click();
    await p.getByText("I principali istituti hanno guadagnato").first().waitFor();
    await p.getByRole("button", { name: "Ripulisci", exact: true }).click();
    await p.getByRole("button", { name: "Usa l'Assistente" }).click({ timeout: 2000 }).catch(() => {});
    await p.locator("[data-news-cleaned]").first().waitFor({ timeout: 5000 });
    await p.getByRole("button", { name: "Riassumi in italiano", exact: true }).click();
    await p.getByText("L'articolo racconta la seduta di ieri").first().waitFor({ timeout: 15000 });
    await p.getByRole("button", { name: "Riassumi in italiano", exact: true }).waitFor({ timeout: 15000 });
    await pause(p, 600);
  },
  async impostazioni(p) {
    await p.keyboard.press("Meta+Comma");
    await p.getByRole("heading", { name: "Impostazioni" }).waitFor();
    await pause(p, 400);
  },
  async dashboard(p) {
    await p.getByRole("button", { name: "Dashboard" }).first().click();
    await pause(p);
    await p.getByRole("button", { name: /^(Ri)?[Cc]ontrolla$/ }).click();
    await pause(p, 1500);
  },
  async "multi-query"(p) {
    const multi = p.getByRole("button", { name: "Query multi-server" }).first();
    if (!(await multi.isVisible())) await p.getByRole("button", { name: "Più server" }).first().click(); // closed folder
    await multi.click();
    await pause(p);
    await p.getByRole("button", { name: "tutte", exact: true }).first().click().catch(() => {});
    await p.getByRole("button", { name: /^Esegui su/ }).click();
    await pause(p, 1200);
  },
};

let failed = 0;
for (const [name, steps] of Object.entries(shots)) {
  if (only.length && !only.includes(name)) continue;
  const p = await page();
  try {
    await steps(p);
    await p.screenshot({ path: path.join(out, `${name}.jpg`), type: "jpeg", quality: 82 });
    console.log("✓", name);
  } catch (e) {
    failed++;
    console.error("✗", name, "—", e.message.split("\n")[0]);
  } finally {
    await p.close();
  }
}
await browser.close();
await server.close();
process.exit(failed ? 1 : 0);
