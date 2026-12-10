/**
 * «Seleziona tutto» (⌘A, Skipper's Modifica menu, src-tauri/src/appmenu.rs). macOS gives a menu's
 * shortcut to the menu before the page, and the predefined item's native `selectAll:` reaches a
 * CodeMirror editor as a DOM selection of the lines it has drawn: only the visible part of a long
 * file was selected. So the item is Skipper's own: an editor gets its whole text, the interface
 * gets ⌘A as a key (the files list, the terminal) and, when nobody takes it, AppKit's own
 * `selectAll:` goes to whoever has the keyboard (a web page, a field, text).
 */
import { invoke } from "@tauri-apps/api/core";
import { EditorSelection, EditorState, Prec, StateEffect, StateField } from "@codemirror/state";
import { EditorView } from "@codemirror/view";

/*
 * After a select-all, CodeMirror writes the selection into the DOM, which holds only the drawn
 * lines; WebKit adjusts that DOM selection and reports it back (`selectionchange`), and
 * CodeMirror reads it as the user's: the selection shrank to the visible lines (its own fix for
 * this is only for Chrome and iOS). So, after a select-all and until a key, a click or an edit,
 * a narrower selection coming from the DOM is ignored.
 */
const arm = StateEffect.define<boolean>();
const armed = StateField.define<boolean>({
  create: () => false,
  update(on, tr) {
    for (const e of tr.effects) if (e.is(arm)) return e.value;
    if (tr.docChanged) return false;
    return on && (!tr.selection || isAll(tr.state));
  },
});
const isAll = (st: EditorState) => st.selection.ranges.length === 1 && st.selection.main.from === 0 && st.selection.main.to === st.doc.length;
const disarm = (view: EditorView) => {
  if (view.state.field(armed, false)) view.dispatch({ effects: arm.of(false) });
  return false;
};
const guard = [
  armed,
  EditorState.transactionFilter.of((tr) => {
    if (!tr.startState.field(armed, false) || tr.docChanged || !tr.selection || tr.effects.some((e) => e.is(arm))) return tr;
    const n = tr.selection;
    if (n.ranges.length === 1 && !n.main.empty && !isAll(tr.state)) return { effects: tr.effects };
    return tr;
  }),
  // The user's own keys and clicks change the selection again (before the keymap runs).
  Prec.highest(EditorView.domEventHandlers({ keydown: (_e, v) => disarm(v), mousedown: (_e, v) => disarm(v), touchstart: (_e, v) => disarm(v) })),
];

/** The whole text of an editor, kept whole even if WebKit reports back only the drawn lines. */
export function selectAllIn(view: EditorView) {
  if (view.state.field(armed, false) === undefined) view.dispatch({ effects: StateEffect.appendConfig.of(guard) });
  view.dispatch({ selection: EditorSelection.single(0, view.state.doc.length), effects: arm.of(true), userEvent: "select" });
}

// ⌘A typed in an editor (when the key reaches the page before the menu): the same.
window.addEventListener(
  "keydown",
  (e) => {
    if (!e.metaKey || e.ctrlKey || e.altKey || e.shiftKey || e.key.toLowerCase() !== "a") return;
    const dom = e.target instanceof Element ? e.target.closest<HTMLElement>(".cm-editor") : null;
    const view = dom ? EditorView.findFromDOM(dom) : null;
    if (!view) return;
    e.preventDefault();
    e.stopPropagation();
    selectAllIn(view);
  },
  true,
);

export function selectAll() {
  // The keyboard in a web page: its native view has the focus, not this document.
  const el = document.hasFocus() ? document.activeElement : null;
  // A read-only editor (a truncated log) does not take the focus: its text selection says where the click was.
  const anchor = document.hasFocus() ? window.getSelection()?.anchorNode : null;
  const anchorEl = anchor instanceof Element ? anchor : anchor?.parentElement;
  const focused = el?.closest<HTMLElement>(".cm-editor");
  const clicked = !focused && !el?.closest("input, textarea") ? anchorEl?.closest<HTMLElement>(".cm-editor") : null;
  const clickedView = clicked ? EditorView.findFromDOM(clicked) : null;
  const view = focused ? EditorView.findFromDOM(focused) : clickedView && !clickedView.contentDOM.isContentEditable ? clickedView : null;
  if (view) return selectAllIn(view);
  // A field selects its own text natively; the terminal's hidden textarea is not a field.
  const field = (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) && !el.closest(".xterm");
  if (el && !field) {
    // ⌘A as the interface would have received it without the menu.
    const ev = new KeyboardEvent("keydown", { key: "a", code: "KeyA", metaKey: true, bubbles: true, cancelable: true });
    if (!el.dispatchEvent(ev)) return;
  }
  void invoke("select_all_native").catch(() => {});
}
