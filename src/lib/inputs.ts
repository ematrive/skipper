/**
 * Text fields without macOS "smart" typing: no automatic capital letter ("sinlog" stays
 * "sinlog"), no autocorrect, no red spell-check underline. Applied to every input, textarea
 * and contenteditable (CodeMirror, xterm) as soon as it appears in the page, and again on
 * focus. A field that sets the attributes itself keeps its own; `data-autocorrect` opts out.
 * Can be switched off from Impostazioni (then the system preference applies).
 */
const SEL = "input, textarea, [contenteditable='true'], [contenteditable='']";
const TEXT_TYPES = new Set(["", "text", "search", "email", "url", "password", "tel", "number"]);

let enabled = true;

function plain(el: Element) {
  if (!(el instanceof HTMLElement) || el.hasAttribute("data-autocorrect")) return;
  if (el instanceof HTMLInputElement && !TEXT_TYPES.has(el.type)) return;
  if (el.hasAttribute("data-plain")) return;
  // Only what the field doesn't set itself; remembered so that switching off removes exactly that.
  const set = ATTRS.filter(([a]) => !el.hasAttribute(a));
  for (const [a, v] of set) el.setAttribute(a, v);
  el.setAttribute("data-plain", set.map(([a]) => a).join(" "));
}
const ATTRS: [string, string][] = [
  ["autocapitalize", "off"],
  ["autocorrect", "off"],
  ["spellcheck", "false"],
];

/** Puts back the fields as the system wants them. */
function unplain() {
  document.querySelectorAll("[data-plain]").forEach((el) => {
    for (const a of (el.getAttribute("data-plain") ?? "").split(" ").filter(Boolean)) el.removeAttribute(a);
    el.removeAttribute("data-plain");
  });
}

function scan(root: ParentNode) {
  if (root instanceof Element && root.matches(SEL)) plain(root);
  root.querySelectorAll(SEL).forEach(plain);
}

const observer = new MutationObserver((records) => {
  for (const r of records) for (const n of r.addedNodes) if (n instanceof Element) scan(n);
});

function onFocus(e: FocusEvent) {
  if (e.target instanceof Element && e.target.matches(SEL)) plain(e.target);
}

/** Turns the behaviour on (default) or off; off restores what the system decides for new fields. */
export function setPlainInputs(on: boolean) {
  if (on === enabled && (on ? started : true)) return;
  enabled = on;
  if (on) start();
  else {
    observer.disconnect();
    document.removeEventListener("focusin", onFocus, true);
    started = false;
    unplain();
  }
}

let started = false;
function start() {
  if (started || typeof document === "undefined") return;
  started = true;
  scan(document);
  observer.observe(document.documentElement, { childList: true, subtree: true });
  document.addEventListener("focusin", onFocus, true);
}

if (typeof document !== "undefined") {
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start, { once: true });
  else start();
}
