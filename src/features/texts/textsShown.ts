/**
 * The Testi shown in this window, for «Accesso da Claude Code» (`texts_list`, `text_read`): the
 * text as in the editor, not the saved copy that lags behind. Kept apart from TextsView so the
 * answer does not load the editor.
 */
import { invoke } from "@tauri-apps/api/core";
import { fsApi } from "../files/fsApi";
import type { Buffer } from "./TextsView";

/** The tab's name: the file name, or the first line of an untitled text. */
export const tabName = (b: Pick<Buffer, "path" | "name" | "text">) => {
  if (b.path) return b.name;
  const first = (b.text ?? "").split("\n", 1)[0].trim();
  return first ? first.slice(0, 60) : b.name;
};

let shown: { bufs: Buffer[]; active: string | null } | null = null;
export const setShownTexts = (v: typeof shown) => void (shown = v);

type Saved = Omit<Buffer, "text" | "saved"> & { text: string | null; saved: string | null };

/** Texts open (in the editor of this window, else as last saved): id, name, file, unsaved changes, size. */
export async function textsForClaude(): Promise<{ id: string; name: string; path: string | null; unsaved: boolean; active: boolean; chars: number | null }[]> {
  if (shown) {
    const { bufs, active } = shown;
    return bufs.map((b) => ({ id: b.id, name: tabName(b), path: b.path, unsaved: b.text !== b.saved, active: b.id === active, chars: b.text.length }));
  }
  const saved = await invoke<Saved[]>("texts_list");
  return saved.map((b) => ({ id: b.id, name: tabName({ ...b, text: b.text ?? "" }), path: b.path, unsaved: b.text !== null && b.text !== b.saved, active: false, chars: b.text?.length ?? null }));
}

/** A text's content (null: not found). A file not changed is read from disk (at most 200 KB). */
export async function textForClaude(id: string): Promise<{ name: string; path: string | null; text: string } | null> {
  const b: Buffer | Saved | undefined = shown?.bufs.find((x) => x.id === id) ?? (await invoke<Saved[]>("texts_list")).find((x) => x.id === id);
  if (!b) return null;
  if (b.text !== null) return { name: tabName({ ...b, text: b.text }), path: b.path, text: b.text };
  if (!b.path) return null;
  const f = await fsApi.readText("local", b.path, 200_000);
  return { name: b.name, path: b.path, text: f.binary ? "(file binario)" : f.text + (f.truncated ? "\n… (troncato a 200 KB)" : "") };
}
