import { openUrl } from "@tauri-apps/plugin-opener";

/*
 * Links of the interface that ask for a new window (target="_blank", or ⌘/⇧-click) open in the
 * browser. Tauri's opener plugin does this with a script it puts in every webview, the web pages
 * too, where it is refused and swallowed the sites' clicks (Google's «Accedi»): it is off in
 * lib.rs and done here, in Skipper's own interface only.
 */
window.addEventListener("click", (e) => {
  if (e.defaultPrevented || e.button !== 0 || e.altKey) return;
  const a = e.composedPath().find((n): n is HTMLAnchorElement => n instanceof HTMLAnchorElement);
  if (!a?.href) return;
  const target = a.getAttribute("target") ?? a.ownerDocument.querySelector("base[target]")?.getAttribute("target");
  if (target !== "_blank" && !e.metaKey && !e.ctrlKey && !e.shiftKey) return;
  let url: URL;
  try {
    url = new URL(a.href);
  } catch {
    return;
  }
  if (!["http:", "https:", "mailto:", "tel:"].includes(url.protocol)) return;
  e.preventDefault();
  void openUrl(url.toString()).catch(() => {});
});
