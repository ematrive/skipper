/**
 * A file's change in a unified view (git style), highlighted for its language: deleted lines in
 * red above the added ones. Editable (proposals: the user may fix the agent's text, with
 * «↶ Annulla modifica» on every block) or read-only (files changed during a session).
 */
import type { Extension } from "@codemirror/state";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import CodeMirror from "@uiw/react-codemirror";
import { useEffect, useMemo, useState } from "react";
import { useTheme } from "../../lib/theme";
import { compareTheme, unifiedCompare } from "../files/Compare";
import { detectType, fileType } from "../files/fileTypes";

export function FileDiff({ name, before, value, onChange, editable, height }: { name: string; before: string; value: string; onChange?: (text: string) => void; editable: boolean; height: number | string }) {
  const { resolved } = useTheme();
  const [lang, setLang] = useState<Extension>([]);
  useEffect(() => {
    let alive = true;
    void fileType(detectType(name.split("/").pop() ?? name, value.split("\n", 1)[0]))
      .load()
      .then((e) => alive && setLang(e), () => {});
    return () => {
      alive = false;
    };
  }, [name]); // eslint-disable-line react-hooks/exhaustive-deps
  const extensions = useMemo(
    () => [lang, unifiedCompare(before, true, editable), compareTheme, EditorView.lineWrapping, ...(editable ? [] : [EditorState.readOnly.of(true), EditorView.editable.of(false)])],
    [lang, before, editable],
  );
  return (
    <CodeMirror
      value={value}
      onChange={onChange}
      theme={resolved}
      height={typeof height === "number" ? `${height}px` : height}
      className="text-xs"
      extensions={extensions}
      basicSetup={{ autocompletion: false, highlightActiveLine: editable, foldGutter: false }}
    />
  );
}
