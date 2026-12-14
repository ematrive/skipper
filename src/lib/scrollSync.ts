/**
 * Editor and Markdown preview side by side («Affiancato») scroll together: the line at the top of
 * the editor is matched with the preview's blocks (`<Markdown lineMarks>`, `data-line`), in both
 * directions. At the end of one, the other goes to its end too; without blocks, in proportion.
 *
 * Who leads is the pane the user last acted on (wheel, pointer, touch, keys, focus), not a time
 * window: the following pane can scroll by itself much later (CodeMirror measuring the lines it has
 * just drawn and correcting its scrollTop, trackpad inertia), and taking that for the user's scroll
 * pulled the preview back up while it was being scrolled down.
 */
import { useEffect } from "react";
import type { EditorView } from "@codemirror/view";

interface Mark {
  line: number;
  top: number;
}

/** The preview's blocks: first line and top, in order (inside `preview`, its scroll included). */
function marks(preview: HTMLElement): Mark[] {
  const base = preview.getBoundingClientRect().top - preview.scrollTop;
  const out: Mark[] = [];
  for (const el of preview.querySelectorAll<HTMLElement>("[data-line]")) {
    const line = Number(el.dataset.line);
    const top = el.getBoundingClientRect().top - base;
    if (Number.isFinite(line) && (!out.length || line > out[out.length - 1].line)) out.push({ line, top });
  }
  return out;
}

/** Linear interpolation over the pairs (`from` → `to`), clamped at the ends. */
export function interpolate(points: { from: number; to: number }[], x: number): number {
  if (!points.length) return 0;
  if (x <= points[0].from) return points[0].to;
  for (let i = 1; i < points.length; i++) {
    const a = points[i - 1];
    const b = points[i];
    if (x <= b.from) return b.from === a.from ? a.to : a.to + ((x - a.from) / (b.from - a.from)) * (b.to - a.to);
  }
  return points[points.length - 1].to;
}

const atEnd = (el: HTMLElement) => el.scrollTop + el.clientHeight >= el.scrollHeight - 2;
const ratio = (el: HTMLElement) => el.scrollTop / Math.max(1, el.scrollHeight - el.clientHeight);
const toEnd = (el: HTMLElement) => (el.scrollTop = el.scrollHeight);

export function useScrollSync(view: EditorView | null, preview: HTMLElement | null, on: boolean) {
  useEffect(() => {
    if (!on || !view || !preview) return;
    const editor = view.scrollDOM;
    /** The pane the user is acting on: only its scrolls move the other one. */
    let driver: "editor" | "preview" = "editor";
    const lead = (d: typeof driver) => () => (driver = d);
    const inputs = ["wheel", "pointerdown", "touchstart", "keydown", "focusin"] as const;
    const toEditor = lead("editor");
    const toPreview = lead("preview");
    /** Height of the editor's top edge in the document (`documentTop` moves with the scroll). */
    const topInDoc = () => editor.getBoundingClientRect().top - view.documentTop;
    /** Line (fractional, 0-based) at the top of the editor. */
    const editorLine = () => {
      const y = topInDoc();
      const block = view.lineBlockAtHeight(y);
      const line = view.state.doc.lineAt(block.from).number - 1;
      const into = block.height ? (y - block.top) / block.height : 0;
      return line + Math.min(1, Math.max(0, into));
    };
    /** The editor's scrollTop that puts this line (fractional) at the top. */
    const lineTop = (line: number) => {
      const doc = view.state.doc;
      const n = Math.min(doc.lines, Math.max(1, Math.floor(line) + 1));
      const block = view.lineBlockAt(doc.line(n).from);
      return block.top + (line - Math.floor(line)) * block.height + editor.scrollTop - topInDoc();
    };

    const fromEditor = () => {
      if (driver !== "editor") return;
      if (atEnd(editor)) return toEnd(preview);
      const m = marks(preview);
      if (!m.length) return void (preview.scrollTop = ratio(editor) * (preview.scrollHeight - preview.clientHeight));
      preview.scrollTop = interpolate(
        m.map((x) => ({ from: x.line, to: x.top })),
        editorLine(),
      );
    };
    const fromPreview = () => {
      if (driver !== "preview") return;
      if (atEnd(preview)) return toEnd(editor);
      const m = marks(preview);
      if (!m.length) return void (editor.scrollTop = ratio(preview) * (editor.scrollHeight - editor.clientHeight));
      const line = interpolate(
        m.map((x) => ({ from: x.top, to: x.line })),
        preview.scrollTop,
      );
      editor.scrollTop = lineTop(line);
    };
    for (const e of inputs) {
      view.dom.addEventListener(e, toEditor, { passive: true });
      preview.addEventListener(e, toPreview, { passive: true });
    }
    editor.addEventListener("scroll", fromEditor, { passive: true });
    preview.addEventListener("scroll", fromPreview, { passive: true });
    return () => {
      for (const e of inputs) {
        view.dom.removeEventListener(e, toEditor);
        preview.removeEventListener(e, toPreview);
      }
      editor.removeEventListener("scroll", fromEditor);
      preview.removeEventListener("scroll", fromPreview);
    };
  }, [view, preview, on]);
}
