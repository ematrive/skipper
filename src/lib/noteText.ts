/**
 * «Note»: the note as the backend keeps it and the plain functions on its text (tasks, search,
 * sorting, reminder times). No dependencies: the tests import it (scripts/tests/notes.test.ts).
 */

/** `prompt`: a prompt for an AI agent, written in its Multitasking project (lib/prompts.ts). */
export type NoteKind = "note" | "todo" | "meeting" | "prompt";

export interface NoteItem {
  id: string;
  kind: NoteKind;
  title: string;
  /** Markdown; `- [ ]` / `- [x]` are tasks. */
  body: string;
  tags: string[];
  pinned: boolean;
  done: boolean;
  /** When it was marked done (set by the backend): the «Completate» list is in this order. */
  doneAt?: string | null;
  /** RFC 3339, UTC. */
  remindAt: string | null;
  reminded: boolean;
  /** Meeting: date and time (local, `2026-11-21T09:30`) and who. */
  meetingAt: string | null;
  attendees: string[];
  /** Prompt: id of its Multitasking project. */
  project?: string | null;
  createdAt: string;
  updatedAt: string;
  /** Only in the answer of a save: the note had changed elsewhere meanwhile (the text overwritten is among its Versioni). */
  conflict?: boolean;
}

export const KIND_LABEL: Record<NoteKind, string> = { note: "Nota", todo: "Da fare", meeting: "Riunione", prompt: "Prompt" };
export const KIND_PLURAL: Record<NoteKind, string> = { note: "Note", todo: "Da fare", meeting: "Riunioni", prompt: "Prompt" };

export function emptyNote(kind: NoteKind = "note"): NoteItem {
  return { id: "", kind, title: "", body: kind === "meeting" ? MEETING_TEMPLATE : kind === "todo" ? "- [ ] " : "", tags: [], pinned: false, done: false, doneAt: null, remindAt: null, reminded: false, meetingAt: null, attendees: [], createdAt: "", updatedAt: "" };
}

export const MEETING_TEMPLATE = "## Ordine del giorno\n\n- \n\n## Note\n\n\n## Decisioni\n\n- \n\n## Azioni\n\n- [ ] \n";

// A task as the Markdown renderer sees it: a list item (`-`, `*`, `1.`) starting with [ ] / [x],
// also inside a quote (`> - [ ]`). Lines in fenced code are not tasks.
const TASK = /^((?:>\s?)*\s*(?:[-*]|\d+\.)\s+\[)( |x|X)(\]\s)/;

function taskLines(body: string): number[] {
  const out: number[] = [];
  let fence = false;
  body.split("\n").forEach((l, i) => {
    if (l.replace(/^(>\s?)*/, "").trimStart().startsWith("```")) fence = !fence;
    else if (!fence && TASK.test(l + " ")) out.push(i);
  });
  return out;
}

/** The text with its `n`-th task (from 0, in the order of the text) checked or not. */
export function toggleTask(body: string, n: number, done: boolean): string {
  const at = taskLines(body)[n];
  if (at === undefined) return body;
  const lines = body.split("\n");
  lines[at] = lines[at].replace(/^((?:>\s?)*\s*(?:[-*]|\d+\.)\s+\[)( |x|X)\]/, (_m, a: string) => `${a}${done ? "x" : " "}]`);
  return lines.join("\n");
}

/** Tasks in a text (the Markdown preview numbers nested blocks with it). */
export const countTasks = (body: string) => taskLines(body).length;

/** Open and total tasks in the text. */
export function taskCount(body: string): { open: number; all: number } {
  const lines = body.split("\n");
  const at = taskLines(body);
  const open = at.filter((i) => TASK.exec(lines[i] + " ")![2] === " ").length;
  return { open, all: at.length };
}

/** The title shown: the note's, else its first line, else «Senza titolo». */
export function noteTitle(n: Pick<NoteItem, "title" | "body">): string {
  if (n.title.trim()) return n.title.trim();
  const first = n.body
    .split("\n")
    .map((l) => l.replace(/^(\s*([-*]|\d+\.)\s+(\[[ xX]\]\s*)?|#+\s*)/, "").trim())
    .find(Boolean);
  return first ? first.slice(0, 80) : "Senza titolo";
}

/** Words (letters and digits, Markdown marks don't count), characters and reading minutes (200 a minute). */
export function wordStats(text: string): { words: number; chars: number; minutes: number } {
  const words = text.match(/[\p{L}\p{N}]+(?:['’][\p{L}\p{N}]+)*/gu)?.length ?? 0;
  return { words, chars: [...text].length, minutes: Math.ceil(words / 200) };
}

/** The note a `[[nome]]` link points to: same title (case and spaces at the ends ignored); among
 *  namesakes the latest. */
export function findNoteByTitle<T extends Pick<NoteItem, "title" | "body" | "updatedAt">>(notes: T[], name: string): T | null {
  const want = name.trim().toLocaleLowerCase("it");
  if (!want) return null;
  let best: T | null = null;
  for (const n of notes) {
    if (noteTitle(n).toLocaleLowerCase("it") !== want) continue;
    if (!best || n.updatedAt > best.updatedAt) best = n;
  }
  return best;
}

/** First text after the title, for the list (Markdown marks out). */
export function snippet(body: string, max = 120): string {
  return body
    .replace(/```[\s\S]*?```/g, " ")
    .replace(/^(\s*>\s?)+/gm, "")
    .replace(/^#+\s.*$/gm, " ")
    .replace(/^\s*([-*]|\d+\.)\s+(\[[ xX]\]\s*)?/gm, "")
    .replace(/[*_`>#]/g, "")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, max);
}

export interface NoteFilter {
  q: string;
  kind: NoteKind | "all";
  tag: string | null;
  showDone: boolean;
}

/** All the words of the search in title, tags, attendees or text (accents ignored). */
export function matches(n: NoteItem, q: string): boolean {
  const words = fold(q).split(/\s+/).filter(Boolean);
  if (!words.length) return true;
  const hay = fold([n.title, n.tags.map((t) => `#${t}`).join(" "), n.attendees.join(" "), n.body].join(" "));
  return words.every((w) => hay.includes(w));
}

const fold = (s: string) => s.toLowerCase().normalize("NFD").replace(/[̀-ͯ]/g, "");

const inKindAndTag = (n: NoteItem, f: NoteFilter) => (f.kind === "all" || n.kind === f.kind) && (!f.tag || n.tags.some((t) => t.toLowerCase() === f.tag!.toLowerCase()));
/** When a done note was done (older ones without the date: their last change). */
const doneWhen = (n: NoteItem) => n.doneAt || n.updatedAt;

/** The list shown: filtered, pinned first, then the latest changed; done ones at the end, the latest done first. */
export function filterNotes(notes: NoteItem[], f: NoteFilter): NoteItem[] {
  return notes
    .filter((n) => inKindAndTag(n, f) && (f.showDone || !n.done || !!f.q.trim()) && matches(n, f.q))
    .sort((a, b) => Number(a.done) - Number(b.done) || (a.done ? doneWhen(b).localeCompare(doneWhen(a)) : Number(b.pinned) - Number(a.pinned) || b.updatedAt.localeCompare(a.updatedAt)));
}

/** Done notes hidden by the filter (same kind and tag, no search): the «N completate · mostra» line. */
export function hiddenDone(notes: NoteItem[], f: NoteFilter): number {
  if (f.showDone || f.q.trim()) return 0;
  return notes.filter((n) => n.done && inKindAndTag(n, f)).length;
}

/** Tags of all the notes with how many notes have each, the most used first (case aside). */
export function tagCounts(notes: NoteItem[]): { tag: string; count: number }[] {
  const n = new Map<string, { tag: string; count: number }>();
  for (const t of notes.flatMap((x) => x.tags)) {
    const k = t.toLowerCase();
    n.set(k, { tag: n.get(k)?.tag ?? t, count: (n.get(k)?.count ?? 0) + 1 });
  }
  return [...n.values()].sort((a, b) => b.count - a.count || a.tag.localeCompare(b.tag));
}

/**
 * How many chips fit in one row `avail` px wide: their widths in order, `gap` between them, and
 * room kept for the «+N» chip (`more` px) whenever some are left out.
 */
export function fitCount(widths: number[], avail: number, gap: number, more: number): number {
  let used = 0;
  for (let i = 0; i < widths.length; i++) {
    used += (i ? gap : 0) + widths[i];
    const left = widths.length - i - 1;
    if (used + (left ? gap + more : 0) > avail) {
      // This one does not fit: the ones before it, with room for «+N».
      let n = i;
      let w = used - widths[i] - (i ? gap : 0);
      while (n > 0 && w + gap + more > avail) w -= widths[--n] + (n ? gap : 0);
      return n;
    }
  }
  return widths.length;
}

/** Tags of all the notes, the most used first. */
export const allTags = (notes: NoteItem[]): string[] => tagCounts(notes).map((x) => x.tag);

/** «Tag1, tag2 #tag3» → the tags. */
export const parseTags = (s: string) => [...new Set(s.split(/[,\s]+/).map((t) => t.replace(/^#/, "").trim()).filter(Boolean))];

/** RFC 3339 (UTC) → value of an <input type="datetime-local"> (local time), and back. */
export function toLocalInput(iso: string | null): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const p = (x: number) => String(x).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`;
}

export function fromLocalInput(v: string): string | null {
  if (!v) return null;
  const d = new Date(v);
  return Number.isNaN(d.getTime()) ? null : d.toISOString();
}

/** «Rimanda»: 10 minutes, 1 hour from now, or tomorrow at 9. */
export function snoozeTime(how: "10m" | "1h" | "tomorrow", now = new Date()): string {
  const d = new Date(now);
  if (how === "10m") d.setMinutes(d.getMinutes() + 10);
  else if (how === "1h") d.setHours(d.getHours() + 1);
  else {
    d.setDate(d.getDate() + 1);
    d.setHours(9, 0, 0, 0);
  }
  return d.toISOString();
}

/** «oggi 14:30», «domani 9:00», «ven 28/11 9:00». */
export function whenLabel(iso: string, now = new Date()): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const time = d.toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" });
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(d) - day(now)) / 86_400_000);
  if (diff === 0) return `oggi ${time}`;
  if (diff === 1) return `domani ${time}`;
  if (diff === -1) return `ieri ${time}`;
  return `${d.toLocaleDateString("it-IT", { weekday: "short", day: "2-digit", month: "2-digit", ...(d.getFullYear() !== now.getFullYear() ? { year: "numeric" } : {}) })} ${time}`;
}
