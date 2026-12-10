/**
 * «Incolla e mantieni lo stile» (⌥⇧⌘V, Skipper's Modifica menu, src-tauri/src/appmenu.rs).
 * In an editor (CodeMirror: Testi, Note, files…) the text as it was copied: no indentation moved
 * (pasteIndent.ts), no link made of a URL (mdEdit.ts). Anywhere else (a web page, a field, the
 * terminal) AppKit's own `pasteAsPlainText:`, to whoever has the keyboard.
 */
import { invoke } from "@tauri-apps/api/core";
import { EditorView } from "@codemirror/view";

export async function pastePlain() {
  // The keyboard in a web page: its native view has the focus, not this document.
  const el = document.hasFocus() ? document.activeElement : null;
  const dom = el?.closest<HTMLElement>(".cm-editor");
  const view = dom ? EditorView.findFromDOM(dom) : null;
  if (!view || view.state.readOnly) return void invoke("paste_plain_native").catch(() => {});
  const text = await import("@tauri-apps/plugin-clipboard-manager").then((c) => c.readText()).catch(() => "");
  if (text) view.dispatch(view.state.replaceSelection(text), { userEvent: "input.paste", scrollIntoView: true });
}
