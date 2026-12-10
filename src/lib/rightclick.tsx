/**
 * Right click everywhere in Skipper: never WebKit's own menu (Ricarica, Inserimento automatico…).
 * Places with a menu of their own (lists, tabs, terminals…) open it and stop the default; here,
 * after them (window, bubbling), what is left: a text field gets Taglia / Copia / Incolla /
 * Seleziona tutto, selected text gets Copia, anything else no menu. `data-native-menu` on an
 * element keeps the system menu inside it. Web pages are views of their own: not touched.
 */
import { EditorView } from "@codemirror/view";
import { createRoot, type Root } from "react-dom/client";
import { ContextMenu, type MenuItem } from "./ContextMenu";
import { selectAllIn } from "./selectAll";

const TEXT_INPUTS = new Set(["text", "search", "url", "tel", "email", "password", "number", ""]);

type Field = HTMLInputElement | HTMLTextAreaElement;

function fieldOf(t: Element): Field | HTMLElement | null {
  // A terminal's hidden input is not a field to paste into from here (it has its own menu).
  if (t.closest(".xterm")) return null;
  const f = t.closest("input, textarea");
  if (f instanceof HTMLTextAreaElement) return f;
  if (f instanceof HTMLInputElement) return TEXT_INPUTS.has(f.type) ? f : null;
  const ce = t.closest<HTMLElement>("[contenteditable]");
  return ce?.isContentEditable ? ce : null;
}

let root: Root | null = null;
function show(x: number, y: number, items: MenuItem[]) {
  if (!root) {
    const host = document.createElement("div");
    // Above everything of Skipper, dialogs and lock screen included (its menu items are fixed).
    host.style.cssText = "position:relative;z-index:1001";
    document.body.appendChild(host);
    root = createRoot(host);
  }
  const close = () => root?.render(null);
  // No mousedown default: the field keeps the focus (one that saves on blur would close first).
  root.render(
    <div onMouseDown={(e) => e.preventDefault()}>
      <ContextMenu x={x} y={y} items={items} onClose={close} />
    </div>,
  );
}

async function clip() {
  return import("@tauri-apps/plugin-clipboard-manager");
}
const copyText = (s: string) => void clip().then((c) => c.writeText(s)).catch(() => {});

const items = (o: { text: string; readOnly: boolean; secret?: boolean; cut: () => void; copy: () => void; paste: (s: string) => void; all: () => void }): MenuItem[] => [
  { label: "Taglia", hint: "⌘X", disabled: o.readOnly || !o.text || o.secret, onClick: () => (copyText(o.text), o.cut()) },
  { label: "Copia", hint: "⌘C", disabled: !o.text || o.secret, onClick: () => (o.copy(), copyText(o.text)) },
  {
    label: "Incolla",
    hint: "⌘V",
    disabled: o.readOnly,
    onClick: () =>
      void clip()
        .then((c) => c.readText())
        .then((s) => s && o.paste(s))
        .catch(() => {}),
  },
  "sep",
  { label: "Seleziona tutto", hint: "⌘A", onClick: o.all },
];

/** A CodeMirror editor: through its own state (the whole text, not only the lines drawn; its undo). */
function editorMenu(view: EditorView): MenuItem[] {
  const st = view.state;
  const text = st.selection.ranges.map((r) => st.sliceDoc(r.from, r.to)).join(st.lineBreak);
  const focus = () => view.focus();
  return items({
    text,
    readOnly: st.readOnly || !view.contentDOM.isContentEditable,
    cut: () => (focus(), view.dispatch(view.state.replaceSelection(""), { userEvent: "delete.cut" })),
    copy: focus,
    paste: (s) => (focus(), view.dispatch(view.state.replaceSelection(s), { userEvent: "input.paste", scrollIntoView: true })),
    all: () => (focus(), selectAllIn(view)),
  });
}

function fieldMenu(el: Field | HTMLElement): MenuItem[] {
  const isField = el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement;
  // What is selected now: the menu's click takes the focus away, it comes back before acting.
  const start = isField ? el.selectionStart : null;
  const end = isField ? el.selectionEnd : null;
  const sel = window.getSelection();
  const range = !isField && sel && sel.rangeCount ? sel.getRangeAt(0).cloneRange() : null;
  const text = isField ? (start != null && end != null ? el.value.slice(start, end) : "") : (sel?.toString() ?? "");
  const readOnly = isField ? el.readOnly || el.disabled : false;
  const secret = el instanceof HTMLInputElement && el.type === "password";
  const restore = () => {
    el.focus({ preventScroll: true });
    try {
      if (isField && start != null && end != null) el.setSelectionRange(start, end);
      else if (range && sel) (sel.removeAllRanges(), sel.addRange(range));
    } catch {
      /* the field changed meanwhile */
    }
  };
  // execCommand: through the field's own input handling (React) and its undo.
  return items({
    text,
    readOnly,
    secret,
    cut: () => (restore(), document.execCommand("delete")),
    copy: restore,
    paste: (s) => (restore(), document.execCommand("insertText", false, s)),
    all: () => (restore(), isField ? el.select() : document.execCommand("selectAll")),
  });
}

window.addEventListener("contextmenu", (e) => {
  if (e.defaultPrevented) return;
  const t = e.target instanceof Element ? e.target : null;
  if (t?.closest("[data-native-menu]")) return;
  e.preventDefault();
  if (!t) return;
  const cm = t.closest<HTMLElement>(".cm-editor");
  const view = cm ? EditorView.findFromDOM(cm) : null;
  if (view) return show(e.clientX, e.clientY, editorMenu(view));
  const field = fieldOf(t);
  if (field) return show(e.clientX, e.clientY, fieldMenu(field));
  // Selected text, right-clicked on it.
  const sel = window.getSelection();
  const text = sel?.toString() ?? "";
  if (text.trim() && sel?.containsNode(t, true)) show(e.clientX, e.clientY, [{ label: "Copia", hint: "⌘C", onClick: () => copyText(text) }]);
});
