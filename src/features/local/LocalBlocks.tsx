/**
 * «Blocchi» of Questo Mac → Connessioni: the rules (host, network, incoming port, incoming to one
 * app), what is applied, and the actions that need the administrator password: Applica, Disattiva
 * tutto, Verifica, Rimuovi tutto. pf can't tell apps apart: the rules hold for the whole Mac.
 */
import { Plus, ShieldCheck, ShieldOff, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { toAppError } from "../../lib/api";
import { notify } from "../../lib/notify";
import type { NetConn } from "../../lib/netwatch";
import { kbitText, NETBLOCK_CHANGED, netblockApi, newRule, parseMbit, targetText, type BlockDir, type BlockProto, type BlockRule, type BlockState, type BlockTarget } from "../../lib/netblock";

const DIR_LABEL: Record<BlockDir, string> = { out: "In uscita", in: "In entrata", both: "Entrambe" };
const PROTO_LABEL: Record<BlockProto, string> = { tcp: "TCP", udp: "UDP", any: "Tutti" };
const KIND_LABEL: Record<BlockTarget["type"], string> = { host: "Host", net: "Indirizzo o rete", any: "Porta del Mac", app: "App (firewall delle applicazioni)" };
const EMERGENCY = "sudo pfctl -a com.apple/250.Connector -F all";

const when = (s: number) => new Date(s * 1000).toLocaleString("it-IT", { dateStyle: "short", timeStyle: "short" });

async function askPassword(title: string, body: string, confirmLabel: string): Promise<string | null> {
  const v = await formDialog({ title, body, fields: [{ name: "password", label: "Password dell'amministratore del Mac", secret: true }], confirmLabel, danger: true });
  return v?.password || null;
}

/** `443`, `1000-2000`, empty: every port. */
function parsePorts(s: string): BlockRule["ports"] | "bad" {
  const t = s.trim();
  if (!t) return null;
  const m = /^(\d{1,5})(?:\s*[-:]\s*(\d{1,5}))?$/.exec(t);
  if (!m) return "bad";
  const from = Number(m[1]);
  const to = Number(m[2] ?? m[1]);
  return from >= 1 && to >= 1 && from <= 65535 && to <= 65535 ? { from: Math.min(from, to), to: Math.max(from, to) } : "bad";
}

const portsText = (p: BlockRule["ports"]) => (!p ? "tutte" : p.from === p.to ? String(p.from) : `${p.from}–${p.to}`);

/** IPv4 in a CIDR (IPv6 only exact). */
function inNet(ip: string, net: string): boolean {
  const [base, lenS] = net.split("/");
  if (!lenS) return ip === base;
  const v4 = (a: string) => (a.split(".").length === 4 ? a.split(".").reduce((n, o) => n * 256 + Number(o), 0) : null);
  const a = v4(ip);
  const b = v4(base);
  if (a === null || b === null) return false;
  const len = Number(lenS);
  const div = 2 ** (32 - len);
  return Math.floor(a / div) === Math.floor(b / div);
}

/** The connections a rule would stop now (to warn about NetBird, SSH, Skipper itself). With
 *  `addrs` (the addresses its name resolves to now) a host is matched by address too. */
export function hits(rule: BlockRule, conns: NetConn[], addrs: string[] = []): NetConn[] {
  const t = rule.target;
  return conns.filter((c) => {
    if (!c.remoteIp || c.dir === "listen" || c.loopback) return false;
    if (rule.dir === "out" && c.dir !== "out") return false;
    if (rule.dir === "in" && c.dir !== "in") return false;
    const port = c.dir === "out" ? c.remotePort : c.localPort;
    if (rule.ports && (port === null || port < rule.ports.from || port > rule.ports.to)) return false;
    if (t.type === "host") return c.host === t.name || (c.host?.endsWith(`.${t.name}`) ?? false) || addrs.some((a) => inNet(c.remoteIp!, a));
    if (t.type === "net") return inNet(c.remoteIp, t.net);
    return false;
  });
}

const VITAL = /netbird|^ssh|sshd|skipper|connector|globalprotect|pangps|openvpn/i;

const vitalApps = (rule: BlockRule, conns: NetConn[], addrs: string[] = []) => [...new Set(hits(rule, conns, addrs).filter((c) => VITAL.test(c.app)).map((c) => c.app))];

/** Asks before saving a rule that would cut NetBird, SSH or Skipper's own connections. */
export async function confirmRisky(rule: BlockRule, conns: NetConn[]): Promise<boolean> {
  const vital = vitalApps(rule, conns);
  if (!vital.length) return true;
  return confirmDialog(
    rule.limit
      ? {
          title: "Questo limite rallenta connessioni importanti",
          body: `Rallenterebbe connessioni aperte adesso da: ${vital.join(", ")}. NetBird, l'accesso ai server o la VPN potrebbero diventare lenti. Aggiungerlo comunque?`,
          confirmLabel: "Aggiungi comunque",
          danger: true,
        }
      : {
          title: "Questo blocco interrompe connessioni importanti",
          body: `Bloccherebbe connessioni aperte adesso da: ${vital.join(", ")}. Potresti perdere NetBird, l'accesso ai server o la VPN. Aggiungerla comunque?`,
          confirmLabel: "Aggiungi comunque",
          danger: true,
        },
  );
}

export function LocalBlocks({ conns }: { conns: NetConn[] }) {
  const [st, setSt] = useState<BlockState | null>(null);
  const [daemon, setDaemon] = useState(false);
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState<string | null>(null);

  useEffect(() => {
    const load = () =>
      void netblockApi.state().then((s) => {
        setSt(s);
        setDaemon(s.applied?.daemon ?? false);
      }, () => {});
    load();
    window.addEventListener(NETBLOCK_CHANGED, load);
    return () => window.removeEventListener(NETBLOCK_CHANGED, load);
  }, []);

  if (!st) return <div className="p-4 text-xs text-zinc-500">Lettura…</div>;
  if (!st.available) return <div className="p-4 text-zinc-500">I blocchi si applicano solo su macOS.</div>;

  const save = async (rules: BlockRule[]) => {
    try {
      setSt(await netblockApi.save(rules));
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };

  /** Runs an action that needs the password; a wrong one asks again. */
  const withPassword = async (title: string, body: string, label: string, run: (pw: string) => Promise<void>) => {
    for (;;) {
      const pw = await askPassword(title, body, label);
      if (!pw) return;
      setBusy(true);
      try {
        await run(pw);
        return;
      } catch (e) {
        const m = toAppError(e).message;
        if (m.includes("password errata")) {
          body = "Password errata, riprova.";
          continue;
        }
        notify(m, "err", { sticky: true });
        return;
      } finally {
        setBusy(false);
      }
    }
  };

  const enabled = st.rules.filter((r) => r.enabled);
  const apps = enabled.filter((r) => r.target.type === "app").length;
  const apply = async () => {
    // Names resolved now: a rule that can't be applied, or that would cut NetBird/SSH/VPN.
    let preview: Awaited<ReturnType<typeof netblockApi.preview>> = [];
    try {
      preview = await netblockApi.preview();
    } catch (e) {
      return notify(toAppError(e).message, "err");
    }
    const bad = preview.flatMap(([, r]) => ("Err" in r ? [r.Err] : []));
    if (bad.length) return notify(`Non si può applicare: ${bad.join("; ")}`, "err", { sticky: true });
    const addrs = (r: BlockRule) => (preview.find(([id]) => id === r.id)?.[1] as { Ok?: string[] })?.Ok ?? [];
    const vital = [...new Set(enabled.filter((r) => !r.limit).flatMap((r) => vitalApps(r, conns, addrs(r))))];
    const slowed = [...new Set(enabled.filter((r) => r.limit).flatMap((r) => vitalApps(r, conns, addrs(r))))];
    if (
      slowed.length &&
      !(await confirmDialog({ title: "I limiti rallentano connessioni importanti", body: `Rallenterebbero connessioni aperte adesso da: ${slowed.join(", ")}. Applicare comunque?`, confirmLabel: "Applica comunque", danger: true }))
    )
      return;
    if (
      vital.length &&
      !(await confirmDialog({ title: "I blocchi interrompono connessioni importanti", body: `Bloccherebbero connessioni aperte adesso da: ${vital.join(", ")}. Potresti perdere NetBird, l'accesso ai server o la VPN. Applicare comunque?`, confirmLabel: "Applica comunque", danger: true }))
    )
      return;
    await withPassword(
      "Applica i blocchi",
      `${enabled.length ? `${enabled.length} regole attive` : "Nessuna regola attiva: i blocchi di Skipper vengono tolti"}.${apps ? " Il firewall delle applicazioni di macOS viene acceso, se è spento." : ""}${daemon ? " Le regole verranno ricaricate anche dopo il riavvio." : ""} La password serve una volta e non viene salvata.`,
      "Applica",
      async (pw) => {
        const next = await netblockApi.apply(pw, daemon);
        setSt(next);
        notify(enabled.length ? "Blocchi applicati" : "Blocchi tolti");
        for (const w of next.warnings) notify(w, "err", { sticky: true });
      },
    );
  };
  const disable = () =>
    withPassword("Disattiva tutti i blocchi", "Tutte le regole di Skipper vengono tolte subito (restano nell'elenco, spente) e pf torna com'era.", "Disattiva tutto", async (pw) => {
      setSt(await netblockApi.disable(pw));
      notify("Blocchi disattivati");
    });
  const remove = async () => {
    if (!(await confirmDialog({ title: "Rimuovi tutto", body: "Toglie i blocchi, cancella tutte le regole e rimuove dal Mac il servizio che le ricarica all'avvio e la cartella di Skipper in /Library/Application Support.", confirmLabel: "Continua", danger: true }))) return;
    await withPassword("Rimuovi tutto", "Serve la password dell'amministratore.", "Rimuovi tutto", async (pw) => {
      setSt(await netblockApi.remove(pw));
      notify("Blocchi rimossi");
    });
  };
  const verify = () =>
    withPassword("Verifica", "Mostra cosa contengono adesso pf e il firewall delle applicazioni.", "Verifica", async (pw) => {
      setReport(await netblockApi.verify(pw));
    });

  const add = async () => {
    const v = await formDialog({
      title: "Nuovo blocco o limite",
      body: "Vale per tutto il Mac, per ogni app. «Limita la banda» rallenta invece di bloccare (download e upload, condivisi da tutti gli indirizzi della regola; la direzione non conta). Per bloccare in entrata una sola app usa il tasto destro su una sua connessione in «Adesso».",
      fields: [
        { name: "action", label: "Azione", value: "block", options: [{ value: "block", label: "Blocca" }, { value: "limit", label: "Limita la banda" }] },
        { name: "kind", label: "Cosa", value: "host", options: [{ value: "host", label: "Un host (nome)" }, { value: "net", label: "Un indirizzo o una rete (1.2.3.4, 1.2.3.0/24)" }, { value: "any", label: "Una porta del Mac, in entrata" }] },
        { name: "value", label: "Host o indirizzo (vuoto per una porta del Mac)", placeholder: "ads.example.com" },
        { name: "dir", label: "Direzione", value: "out", options: (["out", "in", "both"] as BlockDir[]).map((d) => ({ value: d, label: DIR_LABEL[d] })) },
        { name: "proto", label: "Protocollo", value: "any", options: (["any", "tcp", "udp"] as BlockProto[]).map((p) => ({ value: p, label: PROTO_LABEL[p] })) },
        { name: "ports", label: "Porte (443, 1000-2000; vuoto: tutte)" },
        { name: "down", label: "Solo per «Limita»: download massimo in Mbit/s (vuoto: senza limite)", placeholder: "2" },
        { name: "up", label: "Solo per «Limita»: upload massimo in Mbit/s (vuoto: senza limite)", placeholder: "1" },
        { name: "note", label: "Nota" },
      ],
      confirmLabel: "Aggiungi",
    });
    if (!v) return;
    const ports = parsePorts(v.ports ?? "");
    if (ports === "bad") return notify("Porte non valide: un numero da 1 a 65535 o un intervallo", "err");
    const target: BlockTarget = v.kind === "any" ? { type: "any" } : v.kind === "net" ? { type: "net", net: v.value.trim() } : { type: "host", name: v.value.trim() };
    let limit: BlockRule["limit"] = null;
    if (v.action === "limit") {
      if (v.kind === "any") return notify("Un limite di banda va dato a un host, un indirizzo o una rete", "err");
      const down = parseMbit(v.down);
      const up = parseMbit(v.up);
      if (down === "bad" || up === "bad") return notify("Velocità non valida: un numero di Mbit/s fra 0,008 e 10000", "err");
      if (down === null && up === null) return notify("Per «Limita» indica almeno il download o l'upload", "err");
      limit = { down, up };
    }
    const rule: BlockRule = { ...newRule(target, v.kind === "any" ? "in" : limit ? "both" : (v.dir as BlockDir), v.proto as BlockProto, null, v.note ?? ""), ports, limit };
    if (!(await confirmRisky(rule, conns))) return;
    await save([...st.rules, rule]);
  };

  const addrsOf = (id: string) => st.applied?.addrs.find(([r]) => r === id)?.[1] ?? [];
  const leaks = conns.filter((c) => c.leak);
  const banner: Record<BlockState["status"], [string, string]> = {
    off: ["bg-zinc-100 text-zinc-600 dark:bg-zinc-900 dark:text-zinc-400", "Nessun blocco attivo."],
    active: ["bg-emerald-50 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-200", `Blocchi attivi dal ${st.applied ? when(st.applied.at) : ""}${st.applied?.daemon ? ", ricaricati anche dopo il riavvio" : ""}.`],
    pending: ["bg-amber-50 text-amber-800 dark:bg-amber-950 dark:text-amber-200", "Ci sono modifiche da applicare: finché non premi «Applica» valgono le regole di prima."],
    rebooted: ["bg-red-50 text-red-800 dark:bg-red-950 dark:text-red-200", "Il Mac è stato riavviato: pf ha dimenticato le regole e i blocchi NON sono attivi. Premi «Applica»."],
  };

  return (
    <div className="min-h-0 flex-1 overflow-auto p-3 text-xs">
      <div className={`mb-2 flex flex-wrap items-center gap-2 rounded px-3 py-2 ${banner[st.status][0]}`}>
        {st.status === "active" ? <ShieldCheck className="size-4" /> : <ShieldOff className="size-4" />}
        <span className="flex-1">{banner[st.status][1]}</span>
        <button
          className="btn btn-primary py-0.5"
          disabled={busy || (st.status === "off" && !st.rules.length)}
          onClick={() => void apply()}
          title={st.status === "active" ? "Applica di nuovo: i nomi degli host vengono risolti di nuovo, e pf si riaccende se un altro programma l'ha spento" : "Applica le regole attive"}
        >
          {st.status === "active" ? "Riapplica" : "Applica"}
        </button>
        <button className="btn py-0.5" disabled={busy || !st.applied?.rules.length} onClick={() => void disable()} title="Interruttore d'emergenza: toglie subito tutti i blocchi">
          Disattiva tutto
        </button>
        <button className="btn py-0.5" disabled={busy} onClick={() => void verify()} title="Mostra le regole caricate in pf e lo stato del firewall delle applicazioni">
          Verifica
        </button>
      </div>
      {leaks.length > 0 && (
        <div className="mb-2 rounded bg-red-50 px-3 py-2 text-red-800 dark:bg-red-950 dark:text-red-200">
          Blocco non efficace: {leaks.length} connessioni aperte verso indirizzi bloccati ({[...new Set(leaks.map((c) => c.app))].join(", ")}). pf potrebbe essere stato spento o svuotato da un altro programma: premi «Verifica» o applica di nuovo.
        </div>
      )}
      <div className="mb-2 flex flex-wrap items-center gap-3">
        <button className="btn py-0.5" onClick={() => void add()}>
          <Plus className="size-3.5" /> Aggiungi
        </button>
        <label className="flex items-center gap-1" title="Installa un servizio di sistema (LaunchDaemon) che ricarica le regole all'avvio del Mac. Vale dalla prossima applicazione.">
          <input type="checkbox" className="size-3.5" checked={daemon} onChange={(e) => setDaemon(e.target.checked)} /> Mantieni dopo il riavvio
        </label>
        {daemon !== (st.applied?.daemon ?? false) && <span className="text-amber-700 dark:text-amber-300">vale alla prossima «Applica»</span>}
        <div className="flex-1" />
        <button className="btn py-0.5 text-red-600" disabled={busy} onClick={() => void remove()} title="Toglie blocchi, regole, servizio di avvio e file di Skipper">
          <Trash2 className="size-3.5" /> Rimuovi tutto
        </button>
      </div>
      <table className="rtable w-full text-left text-xs">
        <thead className="bg-zinc-100 dark:bg-zinc-900">
          <tr>
            <th className="w-12 px-2 py-1">Attiva</th>
            <th className="px-2 py-1">Azione</th>
            <th className="px-2 py-1">Cosa</th>
            <th className="px-2 py-1">Direzione</th>
            <th className="px-2 py-1">Protocollo</th>
            <th className="px-2 py-1">Porte</th>
            <th className="px-2 py-1">Indirizzi bloccati</th>
            <th className="px-2 py-1">Nota</th>
            <th className="w-8 px-2 py-1" />
          </tr>
        </thead>
        <tbody>
          {st.rules.map((r) => (
            <tr key={r.id} className="border-t border-zinc-100 dark:border-zinc-800">
              <td className="px-2 py-1">
                <input type="checkbox" className="size-3.5" checked={r.enabled} onChange={(e) => void save(st.rules.map((x) => (x.id === r.id ? { ...x, enabled: e.target.checked } : x)))} />
              </td>
              <td className="px-2 py-1 whitespace-nowrap">
                {r.limit ? (
                  <span className="text-sky-700 dark:text-sky-300" title="Limite di banda (dummynet)">
                    Limita{r.limit.down ? ` ↓ ${kbitText(r.limit.down)}` : ""}
                    {r.limit.up ? ` ↑ ${kbitText(r.limit.up)}` : ""}
                  </span>
                ) : (
                  <span className="text-red-700 dark:text-red-300">Blocca</span>
                )}
              </td>
              <td className="px-2 py-1" title={r.target.type === "app" ? r.target.path : KIND_LABEL[r.target.type]}>
                <span className="font-mono">{targetText(r.target)}</span>
                <span className="ml-1 text-zinc-500">{KIND_LABEL[r.target.type]}</span>
              </td>
              <td className="px-2 py-1">{r.limit ? "—" : DIR_LABEL[r.dir]}</td>
              <td className="px-2 py-1">{PROTO_LABEL[r.proto]}</td>
              <td className="px-2 py-1 font-mono">{portsText(r.ports)}</td>
              <td className="max-w-64 truncate px-2 py-1 font-mono text-zinc-500" title={addrsOf(r.id).join(", ")}>
                {r.target.type === "host" ? addrsOf(r.id).join(", ") || "alla prossima «Applica»" : ""}
              </td>
              <td className="px-2 py-1 text-zinc-500">{r.note}</td>
              <td className="px-2 py-1">
                <button className="text-zinc-400 hover:text-red-600" title="Elimina la regola (vale alla prossima «Applica»)" onClick={() => void save(st.rules.filter((x) => x.id !== r.id))}>
                  <Trash2 className="size-3.5" />
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {!st.rules.length && <p className="mt-2 text-zinc-500">Nessuna regola. Aggiungine una qui o con il tasto destro su una connessione in «Adesso».</p>}
      {report && (
        <div className="mt-3">
          <div className="mb-1 flex items-center gap-2 font-medium">
            Verifica
            <button className="text-zinc-400 hover:text-zinc-700" onClick={() => setReport(null)}>
              chiudi
            </button>
          </div>
          <pre className="overflow-auto rounded bg-zinc-100 p-2 font-mono text-[11px] whitespace-pre-wrap dark:bg-zinc-900">{report}</pre>
        </div>
      )}
      <div className="mt-4 space-y-1 text-[11px] text-zinc-500">
        <p>
          I blocchi e i limiti di banda usano pf, il firewall di macOS, e valgono per tutto il Mac: un host bloccato non è raggiungibile da nessuna app. Solo in entrata si può bloccare una singola app, con il firewall delle applicazioni di macOS. Le connessioni verso un host bloccato in uscita
          falliscono subito; quelle già aperte vengono chiuse.
        </p>
        <p>
          Questo Mac, NetBird e i server DNS non si possono bloccare. Se qualcosa va storto e Skipper non risponde, dal Terminale: <code className="rounded bg-zinc-100 px-1 font-mono dark:bg-zinc-900">{EMERGENCY}</code>
        </p>
      </div>
    </div>
  );
}
