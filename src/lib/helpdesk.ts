/**
 * Helpdesk requests (mails to helpdesk@ classified by Claude, see `helpdesk.rs`): the list shared
 * by the pills, the Home card and the sidebar. Reloaded on `helpdesk:changed` (a look at Gmail
 * and at the team archive, a change by the user); new requests and the ones a colleague took
 * become a message here. The listener starts with the first subscriber.
 */
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";
import { helpdeskApi, type HelpdeskChanges, type HelpRequest } from "./api";
import { notify } from "./notify";

let state: HelpRequest[] = [];
const listeners = new Set<() => void>();
let started = false;

/** A pill stays in evidence for a day; then the request waits in the list. */
export const PILL_MS = 24 * 3_600_000;

export function reloadHelpdesk() {
  void helpdeskApi.list().then(
    (l) => {
      state = l;
      listeners.forEach((f) => f());
    },
    () => {},
  );
}

function start() {
  if (started) return;
  started = true;
  reloadHelpdesk();
  void listen<HelpdeskChanges>("helpdesk:changed", ({ payload }) => {
    reloadHelpdesk();
    for (const r of payload?.taken ?? []) notify(`${r.takenBy} ha preso «${r.title}»${r.serverName ? ` (${r.serverName})` : ""}`, "info", { key: `helpdesk-taken-${r.id}` });
  }).catch(() => {});
}

export function useHelpdesk(): HelpRequest[] {
  return useSyncExternalStore(
    (l) => {
      start();
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => state,
  );
}

/** Support requests nobody took yet. */
export const waiting = (l: HelpRequest[]) => l.filter((r) => r.support && r.status === "attesa");
/** The ones shown as pills: waiting and arrived in the last day. */
export const inEvidence = (l: HelpRequest[], now = Date.now()) => waiting(l).filter((r) => now - Date.parse(r.received) < PILL_MS);

/** Replaces one request in the list (after a change by the user). */
export function putHelpRequest(r: HelpRequest) {
  state = state.map((x) => (x.id === r.id ? r : x));
  listeners.forEach((f) => f());
}

/** The requests «Unisci a…» can join `r` to: the others of the last week, the same customer first. */
export function mergeTargets(l: HelpRequest[], r: HelpRequest, now = Date.now()) {
  const same = (x: HelpRequest) => !!r.fromDomain && x.fromDomain === r.fromDomain;
  return l
    .filter((x) => x.id !== r.id && x.status !== "unita" && now - Date.parse(x.lastAt || x.received) < 7 * 86_400_000)
    .sort((a, b) => Number(same(b)) - Number(same(a)) || b.received.localeCompare(a.received));
}

/** Gmail search for the mail of a request (the same for everyone: by Message-ID). */
export const gmailSearch = (r: HelpRequest) => `https://mail.google.com/mail/u/0/#search/${encodeURIComponent(`rfc822msgid:${r.messageId}`)}`;

/** The waiting request a Gmail thread belongs to (one of its Message-IDs is the request's, a
 *  reply or one of its other conversations): an investigation started «Da Gmail» solves it. */
export function requestOfThread(l: HelpRequest[], messageIds: string[]) {
  const ids = new Set(messageIds);
  return l.find((r) => r.support && r.status === "attesa" && [r.messageId, ...(r.followups ?? []), ...(r.roots ?? [])].some((m) => m && ids.has(m))) ?? null;
}

/** Domains of public mail providers: never learnt as a customer's. */
export const PUBLIC_DOMAINS = ["gmail.com", "googlemail.com", "outlook.com", "outlook.it", "hotmail.com", "hotmail.it", "live.com", "live.it", "libero.it", "yahoo.com", "yahoo.it", "icloud.com", "me.com", "tiscali.it", "virgilio.it", "alice.it", "tim.it", "fastwebnet.it", "pec.it", "legalmail.it", "aruba.it"];
